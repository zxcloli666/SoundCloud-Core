pub mod addrs;
pub mod der;
pub mod dpi;
#[cfg(test)]
mod fixture;
pub mod manual;
pub mod model;
pub mod phases;
pub mod probe;
pub mod report;
pub mod route;
pub mod rpc;
pub mod scrub;
pub mod status;
pub mod store;
pub mod summary;
pub mod targets;
pub mod verdict;
pub mod volume;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, FutureExt, Shared};
use futures_util::stream::{self, StreamExt};
use sc_app::{Builder, Slice};
use sc_i18n::Lang;
use sc_net::attempt::{millis, now_ms};
use sc_net::{Net, NetEvent};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::broadcast;

use crate::model::{
    EdgeSnapshot, Hint, Internet, NetCheckState, NetReport, REPORT_VERSION, Remote, ReportAppInfo,
    TargetId, Trigger, Verdict,
};
use crate::probe::{NetProbe, distinct, env_proxy_names};

pub use crate::dpi::{
    CutPlan, DpiAdvice, DpiKind, EXCLUDED_DOMAINS, ExcludeList, VerdictText, addrs_list,
    advice_text, bypass_list, cut_plan, dpi_advice, exclude_list, hint_text, shown_name,
    verdict_text,
};
pub use crate::manual::{
    COLUMNS, Column, ManualAction, ManualStep, Os, cell_title, fix_command, manual_steps,
    show_manual, speed_text, volume_title, volume_tone,
};
pub use crate::model::{
    AppProbe, DnsAnswer, DnsState, DohProbe, DpiTool, EnvInfo, PhaseProbe, RelayRoute, ServiceInfo,
    ServiceRoute, TargetCheck, Tone, Upstream, UpstreamState, VolumeProbe, ZapretConfig,
};
pub use crate::probe::TcpStats;
pub use crate::rpc::{AutoCheckArgs, ReportTextArgs};

pub const SLICE_KEY: &str = "netcheck.state";
pub const STALE_MS: u64 = 2 * 60_000;

const AUTO_GAP: Duration = Duration::from_secs(600);
const AUTO_GAP_MAX: Duration = Duration::from_secs(3600);
const PARALLEL: usize = 6;
const RECENT_EVENTS: usize = 40;
const MAX_REASON: usize = 32;
const ENV_BUDGET: Duration = Duration::from_secs(5);

pub type CallStateFn = Arc<dyn Fn() -> BoxFuture<'static, Option<String>> + Send + Sync>;

type Flight = Shared<BoxFuture<'static, Option<NetReport>>>;

#[derive(Clone, Default)]
pub struct NetCheckConfig {
    pub probe: Option<Arc<dyn NetProbe>>,
    pub install: String,
    pub call_state: Option<CallStateFn>,
    pub data_dir: Option<PathBuf>,
}

#[derive(Default)]
struct Memory {
    reports: Vec<NetReport>,
    flight: Option<Flight>,
    finished_ms: Option<u64>,
}

struct Inner {
    net: Net,
    runtime: Handle,
    path: PathBuf,
    install: String,
    probe: Option<Arc<dyn NetProbe>>,
    call_state: Option<CallStateFn>,
    slice: Option<Slice<NetCheckState>>,
    memory: Mutex<Memory>,
}

#[derive(Clone)]
pub struct NetCheck(Arc<Inner>);

pub fn register(app: &mut Builder, net: Net, mut config: NetCheckConfig) -> NetCheck {
    if config.data_dir.is_none() {
        config.data_dir = Some(app.config().data_dir.clone());
    }
    let slice = app.slice(SLICE_KEY, NetCheckState::default());
    let checker = NetCheck::with_slice(net, app.runtime().clone(), config, Some(slice));
    app.provide(checker.clone());
    rpc::register_methods(app);
    checker
}

impl NetCheck {
    pub fn new(net: Net, runtime: Handle, config: NetCheckConfig) -> Self {
        Self::with_slice(net, runtime, config, None)
    }

    fn with_slice(
        net: Net,
        runtime: Handle,
        config: NetCheckConfig,
        slice: Option<Slice<NetCheckState>>,
    ) -> Self {
        let data_dir = config
            .data_dir
            .unwrap_or_else(|| net.data_dir().to_path_buf());
        let path = store::path(&data_dir);
        let install = if config.install.is_empty() {
            "unknown".to_string()
        } else {
            config.install
        };
        let checker = Self(Arc::new(Inner {
            net,
            runtime: runtime.clone(),
            path: path.clone(),
            install,
            probe: config.probe,
            call_state: config.call_state,
            slice,
            memory: Mutex::new(Memory::default()),
        }));
        checker.hydrate(path);
        checker.watch_events();
        checker
    }

    fn hydrate(&self, path: PathBuf) {
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            let loaded = store::load(&path).await;
            let Some(inner) = weak.upgrade() else { return };
            let checker = NetCheck(inner);
            let first = {
                let mut memory = checker.memory();
                if memory.reports.is_empty() {
                    memory.finished_ms = loaded
                        .first()
                        .map(|report| report.at_ms + u64::from(report.duration_ms));
                    memory.reports = loaded;
                }
                memory.reports.first().cloned()
            };
            if let Some(report) = first {
                checker.publish(false, Some(report));
            }
        });
    }

    fn watch_events(&self) {
        let mut events = self.0.net.subscribe();
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(NetEvent::AutoCheckRequested { reason }) => {
                        let Some(inner) = weak.upgrade() else { break };
                        NetCheck(inner).auto(&reason);
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.0
            .memory
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn publish(&self, running: bool, report: Option<NetReport>) {
        if let Some(slice) = &self.0.slice {
            slice.set(NetCheckState { running, report });
        }
    }

    pub async fn run(&self) -> Result<NetReport, String> {
        self.0.net.trace_state().open_debug();
        let flight = self.start(Trigger::Manual, None);
        flight
            .await
            .ok_or_else(|| "network check failed".to_string())
    }

    pub fn auto(&self, reason: &str) {
        if !auto_due(&self.memory(), now_ms()) {
            return;
        }
        let cleaned = reason_of(reason);
        let reason = (!cleaned.is_empty()).then_some(cleaned);
        drop(self.start(Trigger::Auto, reason));
    }

    pub fn last(&self) -> Option<NetReport> {
        self.memory().reports.first().cloned()
    }

    pub fn report_text(&self) -> Option<String> {
        self.report_text_in(Lang::En)
    }

    pub fn report_text_in(&self, lang: Lang) -> Option<String> {
        self.last().map(|report| report::text_in(&report, lang))
    }

    pub fn text_within(&self, age: Duration) -> Option<String> {
        self.text_within_in(age, Lang::En)
    }

    pub fn text_within_in(&self, age: Duration, lang: Lang) -> Option<String> {
        let report = self.last()?;
        let age_ms = now_ms().saturating_sub(report.at_ms + u64::from(report.duration_ms));
        (age_ms <= age.as_millis() as u64).then(|| report::text_in(&report, lang))
    }

    pub async fn verdict(&self) -> Option<Value> {
        status::verdict(&self.0.net).await
    }

    pub fn state(&self) -> NetCheckState {
        let memory = self.memory();
        let running = memory
            .flight
            .as_ref()
            .is_some_and(|flight| flight.peek().is_none());
        NetCheckState {
            running,
            report: memory.reports.first().cloned(),
        }
    }

    fn start(&self, trigger: Trigger, reason: Option<String>) -> Flight {
        let mut memory = self.memory();
        if let Some(flight) = memory
            .flight
            .as_ref()
            .filter(|flight| flight.peek().is_none())
        {
            return flight.clone();
        }
        let this = self.clone();
        let task = self
            .0
            .runtime
            .spawn(async move { this.execute(trigger, reason).await });
        let flight = async move { task.await.ok() }.boxed().shared();
        memory.flight = Some(flight.clone());
        flight
    }

    fn app_info(&self) -> ReportAppInfo {
        ReportAppInfo {
            version: self.0.net.app_version().to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            install: self.0.install.clone(),
        }
    }

    fn edge_snapshot(&self) -> EdgeSnapshot {
        let edge = self.0.net.edge();
        EdgeSnapshot {
            pins: edge.pins(),
            pool: edge.relay_pool(),
            pro: edge.pro_pins(),
        }
    }

    async fn detect_env(&self) -> (Option<EnvInfo>, bool) {
        let Some(probe) = self.0.probe.as_ref() else {
            return (None, true);
        };
        let Ok(mut info) = tokio::time::timeout(ENV_BUDGET, probe.detect_env()).await else {
            return (None, false);
        };
        info.dpi = distinct(info.dpi);
        let api_url = format!("https://{}/", self.0.net.edge().primary_relay_host("api"));
        info.proxy = self.0.net.is_proxied(&api_url);
        info.env_proxy = env_proxy_names();
        (Some(info), false)
    }

    async fn execute(&self, trigger: Trigger, reason: Option<String>) -> NetReport {
        let started = Instant::now();
        let call = match &self.0.call_state {
            Some(fetch) => fetch().await,
            None => None,
        };
        let list = targets::targets(
            self.0.net.edge(),
            call.as_deref().is_some_and(|state| state != "off"),
        );
        let ours: Vec<bool> = list.iter().map(targets::Target::ours).collect();
        let hosts = list
            .iter()
            .filter(|target| target.ours())
            .map(|target| target.host.clone())
            .collect();
        let mut report = NetReport {
            version: REPORT_VERSION,
            at_ms: now_ms(),
            trigger,
            reason,
            duration_ms: 0,
            app: self.app_info(),
            verdict: Verdict::Checking,
            hint: Hint::None,
            remote: Remote::Unknown,
            internet: Internet::Unknown,
            targets: list.iter().map(targets::Target::pending).collect(),
            doh: Vec::new(),
            env: None,
            probe_missing: self.0.probe.is_none(),
            edge: self.edge_snapshot(),
            recent: self.0.net.attempts().recent_paths(RECENT_EVENTS),
            addrs: Vec::new(),
            volume: None,
            relay_volume: Vec::new(),
            pro_volume: Vec::new(),
            call,
        };
        self.publish(true, Some(report.clone()));
        let size = volume::size(trigger);
        let net = &self.0.net;
        let os_probe = self.0.probe.as_deref();
        let collect = async {
            let mut checks = stream::iter(list.into_iter().enumerate())
                .map(|(at, target)| async move {
                    let volume = async {
                        if targets::direct_allowed(net, trigger) {
                            volume::of(net, &target, size).await
                        } else {
                            None
                        }
                    };
                    let (mut check, volume) =
                        tokio::join!(targets::check(net, &target, os_probe, trigger), volume);
                    check.volume = volume;
                    (at, check)
                })
                .buffer_unordered(PARALLEL);
            while let Some((at, mut check)) = checks.next().await {
                scrub::target(&mut check);
                report.targets[at] = check;
                self.publish(true, Some(report.clone()));
            }
        };
        let environment = self.detect_env();
        let providers = async {
            if targets::direct_allowed(net, trigger) {
                targets::doh_providers(net).await
            } else {
                Vec::new()
            }
        };
        let known = addrs::known(net, hosts);
        let ((), doh, (env, probe_missing), known) =
            tokio::join!(collect, providers, environment, known);
        report.doh = doh;
        report.volume = volume::primary(&report.targets);
        report.relay_volume = volume::of_kind(&report.targets, TargetId::Relay);
        report.pro_volume = volume::of_kind(&report.targets, TargetId::Pro);
        report.env = env;
        report.probe_missing = probe_missing;
        let checked: Vec<_> = report
            .targets
            .iter()
            .zip(ours)
            .filter(|(_, ours)| *ours)
            .map(|(check, _)| check.clone())
            .collect();
        report.addrs = addrs::ours(&checked, known);
        let online = targets::internet_seen(&report.targets, &report.doh);
        let main_ok = report
            .targets
            .iter()
            .any(|target| target.carries(route::API));
        let (internet, remote) = tokio::join!(
            async {
                if online {
                    Internet::Online
                } else {
                    status::internet(net.client()).await
                }
            },
            async {
                if !main_ok {
                    status::remote(net).await
                } else {
                    Remote::Unknown
                }
            }
        );
        report.internet = internet;
        report.remote = remote;
        report.verdict = verdict::with_volume(
            verdict::verdict(&report.targets, internet, remote),
            report.volume.as_ref(),
        );
        report.hint = verdict::hint(report.verdict, report.env.as_ref(), &report.targets);
        let pro_carries = report.pro_volume.iter().any(|volume| !volume.cut);
        if verdict::nothing_carries(report.verdict, &report.relay_volume) && pro_carries {
            net.edge()
                .escalate_all("net check: nothing carries, pro does");
        } else if verdict::relays_lag(&report.relay_volume) && pro_carries {
            net.edge()
                .escalate_relayed("net check: relays lag, pro carries");
        }
        report.recent = net.attempts().recent_paths(RECENT_EVENTS);
        report.edge = self.edge_snapshot();
        report.duration_ms = millis(started.elapsed());
        scrub::report(&mut report);
        self.finish(&report).await;
        report
    }

    async fn finish(&self, report: &NetReport) {
        let bytes = {
            let mut memory = self.memory();
            let mut reports = std::mem::take(&mut memory.reports);
            reports.insert(0, report.clone());
            let (kept, bytes) = store::bounded(reports);
            memory.reports = kept;
            memory.finished_ms = Some(now_ms());
            memory.flight = None;
            bytes
        };
        store::save(&self.0.path, bytes).await;
        for line in report::log_lines(report) {
            tracing::info!("{line}");
        }
        self.publish(false, Some(report.clone()));
    }
}

pub fn is_stale(report: Option<&NetReport>, now_ms: u64) -> bool {
    report.is_none_or(|report| now_ms.saturating_sub(report.at_ms) > STALE_MS)
}

pub fn shown_verdict(report: Option<&NetReport>, running: bool, failed: bool) -> Verdict {
    if running {
        return Verdict::Checking;
    }
    if let Some(report) = report
        && report.verdict != Verdict::Checking
    {
        return report.verdict;
    }
    if failed {
        Verdict::Unknown
    } else {
        Verdict::Checking
    }
}

fn auto_due(memory: &Memory, now: u64) -> bool {
    let gap = auto_gap(&memory.reports).as_millis() as u64;
    let recent = memory
        .finished_ms
        .is_some_and(|at| now.saturating_sub(at) < gap);
    let running = memory
        .flight
        .as_ref()
        .is_some_and(|flight| flight.peek().is_none());
    !running && !recent
}

fn auto_gap(reports: &[NetReport]) -> Duration {
    let Some(last) = reports.first() else {
        return AUTO_GAP;
    };
    let streak = reports
        .iter()
        .take_while(|report| {
            report.trigger == Trigger::Auto
                && report.verdict == last.verdict
                && report.hint == last.hint
        })
        .count();
    let doublings = streak.saturating_sub(1).min(3) as u32;
    AUTO_GAP.saturating_mul(1 << doublings).min(AUTO_GAP_MAX)
}

fn reason_of(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(MAX_REASON)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::future::{self, FutureExt};
    use sc_diag::diag::Service;
    use sc_net::attempt::{Attempt, AttemptRing, Role};
    use sc_net::edge::Tier;
    use sc_net::fail::FailKind;

    use crate::fixture::sample;
    use crate::model::{Hint, NetReport, Trigger, Verdict};
    use crate::{Memory, STALE_MS, auto_due, auto_gap, is_stale, reason_of, shown_verdict};

    const MINUTE_MS: u64 = 60_000;

    fn auto(verdict: Verdict) -> NetReport {
        NetReport {
            trigger: Trigger::Auto,
            verdict,
            hint: Hint::Zapret,
            ..sample(0)
        }
    }

    #[test]
    fn auto_runs_back_off_while_the_verdict_stays_the_same() {
        let minutes = |reports: &[NetReport]| auto_gap(reports).as_secs() / 60;
        assert_eq!(minutes(&[]), 10);
        let same = auto(Verdict::RelayOnly);
        assert_eq!(minutes(std::slice::from_ref(&same)), 10);
        assert_eq!(minutes(&[same.clone(), same.clone()]), 20);
        assert_eq!(minutes(&[same.clone(), same.clone(), same.clone()]), 40);
        assert_eq!(minutes(&vec![same.clone(); 5]), 60);
        let changed = [auto(Verdict::Reset), same.clone(), same.clone()];
        assert_eq!(minutes(&changed), 10);
        let manual = [same.clone(), sample(0), same.clone()];
        assert_eq!(minutes(&manual), 10);
        let rehinted = NetReport {
            hint: Hint::None,
            ..same.clone()
        };
        assert_eq!(minutes(&[same, rehinted]), 10);
        assert!(auto_gap(&vec![auto(Verdict::Offline); 5]) <= Duration::from_secs(3600));
    }

    #[test]
    fn an_automatic_check_waits_for_the_gap_and_never_overlaps() {
        let now = 100 * MINUTE_MS;
        assert!(auto_due(&Memory::default(), now));
        let finished = |ago: u64, reports: Vec<NetReport>| Memory {
            reports,
            finished_ms: Some(now - ago * MINUTE_MS),
            ..Memory::default()
        };
        assert!(!auto_due(&finished(5, Vec::new()), now));
        assert!(auto_due(&finished(10, Vec::new()), now));
        let streak = vec![auto(Verdict::Reset); 2];
        assert!(!auto_due(&finished(15, streak.clone()), now));
        assert!(auto_due(&finished(20, streak), now));
        let running = Memory {
            flight: Some(future::pending().boxed().shared()),
            ..Memory::default()
        };
        assert!(!auto_due(&running, now));
    }

    #[test]
    fn a_reason_from_the_frontend_is_short_and_plain() {
        assert_eq!(reason_of("main-down"), "main-down");
        assert_eq!(reason_of("x?session_id=1&y"), "xsessionid1y");
        assert_eq!(reason_of(&"a".repeat(100)).len(), 32);
    }

    #[test]
    fn the_net_check_reads_the_attempt_ring() {
        let ring = AttemptRing::new();
        let origin = "paths-view.scnative.dev";
        let make = |origin: &str, status: u16, fail: Option<FailKind>| Attempt {
            at_ms: 1,
            trace: "t".repeat(32),
            span: "s".repeat(16),
            debug: false,
            service: Service::Api,
            method: "GET".to_string(),
            path: "/".to_string(),
            hop: "direct".to_string(),
            origin: origin.to_string(),
            tier: Tier::Relay,
            role: Role::Hedge,
            source: "audio",
            status,
            ms: 12,
            error: None,
            fail,
            bytes: 0,
        };
        ring.record(make(origin, 0, Some(FailKind::Reset)));
        ring.record(make(origin, 502, None));
        ring.record(make("", 200, None));
        let mine: Vec<_> = ring
            .recent_paths(300)
            .into_iter()
            .filter(|event| event.origin == origin)
            .collect();
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0].status, Some(502));
        assert!(!mine[0].ok);
        assert_eq!(mine[1].fail, Some(FailKind::Reset));
        assert_eq!(mine[1].status, None);
        assert_eq!(mine[1].ms, Some(12));
        assert_eq!(mine[1].role, Role::Hedge);
        assert!(
            ring.recent_paths(300)
                .iter()
                .all(|event| !event.origin.is_empty())
        );
    }

    #[test]
    fn stale_and_shown_verdict_match_old_frontend_rules() {
        let report = sample(10_000);
        assert!(is_stale(None, 10_000));
        assert!(!is_stale(Some(&report), 10_000 + STALE_MS));
        assert!(is_stale(Some(&report), 10_000 + STALE_MS + 1));

        assert_eq!(shown_verdict(Some(&report), true, false), Verdict::Checking);
        assert_eq!(shown_verdict(Some(&report), false, false), Verdict::Ok);
        let checking = NetReport {
            verdict: Verdict::Checking,
            ..report
        };
        assert_eq!(
            shown_verdict(Some(&checking), false, true),
            Verdict::Unknown
        );
        assert_eq!(shown_verdict(None, false, false), Verdict::Checking);
        assert_eq!(shown_verdict(None, false, true), Verdict::Unknown);
    }
}
