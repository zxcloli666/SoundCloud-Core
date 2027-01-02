use std::net::IpAddr;
use std::time::{Duration, Instant};

use sc_net::attempt::millis;
use sc_net::dns::{self, doh};
use sc_net::fail::{Fail, FailKind, Phase};
use sc_net::{Net, wreq};

use super::Target;
use super::vpn::check_vpn;
use crate::model::{AppProbe, DnsAnswer, PhaseProbe, TargetCheck, TargetId, Tone, Trigger};
use crate::phases::{self, Budget, Tls};
use crate::probe::NetProbe;
use crate::route::{self, API};
use crate::verdict;

const HTTPS_PORT: u16 = 443;
pub(super) const SYSTEM_DNS_BUDGET: Duration = Duration::from_secs(6);
pub(super) const APP_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const APP_RETRY_FLOOR: Duration = Duration::from_secs(3);
pub(super) const TARGET_CAP: Duration = Duration::from_secs(30);
const CAP_MARGIN: Duration = Duration::from_secs(1);

pub async fn check(
    net: &Net,
    target: &Target,
    os_probe: Option<&dyn NetProbe>,
    trigger: Trigger,
) -> TargetCheck {
    if target.id == TargetId::Vpn {
        return match tokio::time::timeout(TARGET_CAP, check_vpn(net, target)).await {
            Ok(check) => check,
            Err(_) => {
                let mut check = target.pending();
                check.app = Some(AppProbe {
                    fail: Some(Fail::timeout_after(millis(TARGET_CAP))),
                    ..AppProbe::default()
                });
                check.cells = verdict::cells(&check);
                check
            }
        };
    }
    let client = net.direct_client();
    let routed = async {
        match (target.id, &target.node) {
            (TargetId::Relay, Some(node)) => route::of(node, client).await,
            (TargetId::Pro, _) => Some(route::through_pro(net, &target.host).await),
            _ => None,
        }
    };
    let checked = async { tokio::join!(inspect(net, target, os_probe, trigger), routed) };
    match tokio::time::timeout(TARGET_CAP, checked).await {
        Ok((mut check, route)) => {
            check.ok &= route.as_ref().is_none_or(|route| route.carries(API));
            check.route = route;
            check
        }
        Err(_) => {
            let mut check = target.pending();
            check.app = Some(AppProbe {
                fail: Some(Fail::timeout_after(millis(TARGET_CAP))),
                ..AppProbe::default()
            });
            check.cells = verdict::cells(&check);
            check
        }
    }
}

async fn inspect(
    net: &Net,
    target: &Target,
    os_probe: Option<&dyn NetProbe>,
    trigger: Trigger,
) -> TargetCheck {
    let started = Instant::now();
    let host = target.host.as_str();
    let path = target.path();
    let url = format!("https://{host}{path}");
    let proxied = net.is_proxied(&url);
    let client = net.direct_client();
    if proxied && trigger == Trigger::Auto {
        return through_proxy(target, client, &url).await;
    }
    let (system, doh) = tokio::join!(system_answer(host), doh_answer(net.doh(), host));
    let system_ip = system.addrs.iter().copied().find(|ip| !dns::garbage(*ip));
    let doh_ip = doh.addrs.first().copied();
    let disjoint = verdict::disjoint(&system, Some(&doh));
    let probe_ip = if proxied { None } else { system_ip.or(doh_ip) };
    let second_ip = if disjoint && system_ip.is_some() && !proxied {
        doh_ip
    } else {
        None
    };
    let (probe, doh_probe, app) = tokio::join!(
        manual(host, path, probe_ip, os_probe),
        manual(host, path, second_ip, os_probe),
        app_path(client, &url)
    );
    let probe = probe.map(|mut probe| {
        probe.dns_ms = if system_ip.is_some() {
            system.ms
        } else {
            doh.ms
        };
        probe
    });
    let probe_ok = probe.as_ref().map(PhaseProbe::passed);
    if disjoint && probe_ok == Some(false) {
        net.dns().suspect(host);
    }
    let left = TARGET_CAP.saturating_sub(started.elapsed() + CAP_MARGIN);
    let reached = probe.as_ref().is_some_and(reached);
    let app = retried(Some(client), &url, Some(app), reached, left).await;
    let dns = verdict::dns_state(
        &system,
        Some(&doh),
        probe_ok,
        doh_probe.as_ref().map(PhaseProbe::passed),
    );
    let ok = app
        .as_ref()
        .map_or_else(|| probe_ok.unwrap_or(false), |app| app.ok);
    let total_ms = total(probe.as_ref(), app.as_ref());
    let mut check = TargetCheck {
        id: target.id,
        node: target.node.clone(),
        host: target.host.clone(),
        proxied,
        system,
        doh: Some(doh),
        dns,
        probe,
        doh_probe,
        app,
        ok,
        cells: [Tone::Pending; 4],
        total_ms,
        volume: None,
        route: None,
        vpn: None,
    };
    check.cells = verdict::cells(&check);
    check
}

async fn through_proxy(target: &Target, client: &wreq::Client, url: &str) -> TargetCheck {
    let app = Some(app_path(client, url).await);
    let mut check = target.pending();
    check.proxied = true;
    check.ok = app.as_ref().is_some_and(|app| app.ok);
    check.total_ms = total(None, app.as_ref());
    check.app = app;
    check.cells = verdict::cells(&check);
    check
}

pub(super) fn total(probe: Option<&PhaseProbe>, app: Option<&AppProbe>) -> Option<u32> {
    if let Some(probe) = probe.filter(|probe| probe.passed()) {
        return [
            probe.dns_ms,
            probe.tcp_ms,
            probe.tls_ms,
            probe.first_byte_ms,
        ]
        .into_iter()
        .map(|ms| ms.unwrap_or(0))
        .reduce(u32::saturating_add);
    }
    app.filter(|app| app.ok).and_then(|app| app.ms)
}

async fn manual(
    host: &str,
    path: &str,
    ip: Option<IpAddr>,
    os_probe: Option<&dyn NetProbe>,
) -> Option<PhaseProbe> {
    let ip = ip?;
    let tls = Tls::public()?;
    Some(phases::probe(host, ip, HTTPS_PORT, path, tls, Budget::default(), os_probe).await)
}

async fn system_answer(host: &str) -> DnsAnswer {
    let started = Instant::now();
    match tokio::time::timeout(
        SYSTEM_DNS_BUDGET,
        tokio::net::lookup_host((host, HTTPS_PORT)),
    )
    .await
    {
        Err(_) => DnsAnswer {
            fail: Some(Fail::timeout_after(millis(SYSTEM_DNS_BUDGET))),
            ..DnsAnswer::default()
        },
        Ok(Err(error)) => DnsAnswer {
            ms: Some(millis(started.elapsed())),
            fail: Some(Fail {
                detail: Some(error.to_string()),
                ..Fail::of(FailKind::Dns)
            }),
            ..DnsAnswer::default()
        },
        Ok(Ok(found)) => {
            let mut addrs: Vec<IpAddr> = Vec::new();
            for addr in found {
                if !addrs.contains(&addr.ip()) {
                    addrs.push(addr.ip());
                }
            }
            DnsAnswer {
                addrs,
                ms: Some(millis(started.elapsed())),
                ..DnsAnswer::default()
            }
        }
    }
}

async fn doh_answer(client: &doh::DohClient, host: &str) -> DnsAnswer {
    let started = Instant::now();
    match client.query(host).await {
        Ok(answer) => DnsAnswer {
            addrs: answer.addrs,
            ms: Some(millis(started.elapsed())),
            fail: None,
            provider: Some(answer.provider.to_string()),
        },
        Err(fail) => DnsAnswer {
            ms: Some(millis(started.elapsed())),
            fail: Some(fail),
            ..DnsAnswer::default()
        },
    }
}

async fn app_path(client: &wreq::Client, url: &str) -> AppProbe {
    app_probe(client, url, APP_TIMEOUT).await
}

pub(super) fn reached(probe: &PhaseProbe) -> bool {
    probe.passed()
        || probe.fail.as_ref().is_some_and(|fail| {
            fail.kind == FailKind::Timeout && fail.phase == Some(Phase::FirstByte)
        })
}

pub(super) async fn retried(
    client: Option<&wreq::Client>,
    url: &str,
    first: Option<AppProbe>,
    reached: bool,
    left: Duration,
) -> Option<AppProbe> {
    let timed_out = first
        .as_ref()
        .and_then(|app| app.fail.as_ref())
        .is_some_and(|fail| fail.kind == FailKind::Timeout);
    match client {
        Some(client) if timed_out && reached && left >= APP_RETRY_FLOOR => {
            Some(app_probe(client, url, left.min(APP_TIMEOUT)).await)
        }
        _ => first,
    }
}

pub(crate) async fn app_probe(client: &wreq::Client, url: &str, timeout: Duration) -> AppProbe {
    let started = Instant::now();
    probed(started, client.get(url).timeout(timeout).send().await)
}

pub(crate) fn probed(started: Instant, sent: wreq::Result<wreq::Response>) -> AppProbe {
    match sent {
        Ok(response) => {
            let status = response.status().as_u16();
            AppProbe {
                ok: status < 500,
                status: Some(status),
                ms: Some(millis(started.elapsed())),
                fail: None,
            }
        }
        Err(error) => {
            let ms = millis(started.elapsed());
            AppProbe {
                ok: false,
                status: None,
                ms: Some(ms),
                fail: Some(Fail {
                    after_ms: Some(ms),
                    ..Fail::of_wreq(&error)
                }),
            }
        }
    }
}
