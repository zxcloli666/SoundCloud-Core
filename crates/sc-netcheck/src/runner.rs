use std::time::{Duration, Instant};

use futures_util::stream::{self, StreamExt};
use sc_net::attempt::{millis, now_ms};

use crate::model::{
    EdgeSnapshot, EnvInfo, Hint, Internet, NetReport, REPORT_VERSION, Remote, ReportAppInfo,
    TargetId, Trigger, Verdict,
};
use crate::probe::{distinct, env_proxy_names};
use crate::{NetCheck, addrs, report, route, scrub, status, store, targets, verdict, volume};

const PARALLEL: usize = 6;
const RECENT_EVENTS: usize = 40;
const ENV_BUDGET: Duration = Duration::from_secs(5);

impl NetCheck {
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
            vpn: edge.vpn_pins(),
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

    pub(super) async fn execute(&self, trigger: Trigger, reason: Option<String>) -> NetReport {
        let started = Instant::now();
        let call = match &self.0.call_state {
            Some(fetch) => fetch().await,
            None => None,
        };
        let list = targets::targets_for(
            &self.0.net,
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
                    status::internet(net.direct_client()).await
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
