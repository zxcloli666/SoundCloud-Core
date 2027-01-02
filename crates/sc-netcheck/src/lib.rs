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
mod runner;
pub mod scrub;
pub mod status;
pub mod store;
pub mod summary;
pub mod targets;
pub mod verdict;
pub mod volume;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, Shared};
use sc_app::{Builder, Slice};
use sc_i18n::Lang;
use sc_net::attempt::now_ms;
use sc_net::{Net, NetEvent};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::broadcast;

use crate::model::{NetCheckState, NetReport, Trigger, Verdict};
use crate::probe::NetProbe;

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
    ServiceRoute, ServiceState, TargetCheck, Tone, Upstream, UpstreamState, VolumeProbe,
    VpnProbeInfo, ZapretConfig,
};
pub use crate::probe::TcpStats;
pub use crate::rpc::{AutoCheckArgs, ReportTextArgs};

pub const SLICE_KEY: &str = "netcheck.state";
pub const STALE_MS: u64 = 2 * 60_000;

const AUTO_GAP: Duration = Duration::from_secs(600);
const AUTO_GAP_MAX: Duration = Duration::from_secs(3600);
const MAX_REASON: usize = 32;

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
#[path = "lib_tests.rs"]
mod tests;
