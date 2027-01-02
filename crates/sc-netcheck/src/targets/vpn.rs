use sc_net::Net;
use sc_net::fail::{Fail, FailKind, Phase};

use super::Target;
use super::probe::{app_probe, total, APP_TIMEOUT};
use crate::model::{DnsState, PhaseProbe, TargetCheck, Tone, VpnProbeInfo};
use crate::route;
use crate::verdict;

const HTTPS_PORT: u16 = 443;

pub(super) async fn check_vpn(net: &Net, target: &Target) -> TargetCheck {
    if !net.vpn_active() {
        return target.pending();
    }
    let host = target.host.as_str();
    let path = target.path();
    let url = format!("https://{host}{path}");
    let relay_node = net.edge().relay_pool().into_iter().next();

    let (outcome, app, route) = tokio::join!(
        net.probe_active_vpn(host, HTTPS_PORT, path, true),
        app_probe(net.client(), &url, APP_TIMEOUT),
        async {
            match relay_node.as_deref() {
                Some(node) => route::of(node, net.client()).await,
                None => None,
            }
        }
    );

    let (probe, vpn_info) = match outcome {
        Some(outcome) => {
            let info = VpnProbeInfo {
                profile_name: outcome.server.profile_name,
                server_name: outcome.server.server_name,
                transport: outcome.server.transport,
                security: outcome.server.security,
            };
            let fail = outcome.error.map(|detail| {
                let phase = if outcome.connect_ms.is_none() {
                    Phase::Tcp
                } else if outcome.tls_ms.is_none() {
                    Phase::Tls
                } else {
                    Phase::FirstByte
                };
                Fail {
                    kind: FailKind::Other,
                    phase: Some(phase),
                    after_ms: outcome.first_byte_ms.or(outcome.tls_ms).or(outcome.connect_ms),
                    detail: Some(detail),
                }
            });
            let phase_probe = PhaseProbe {
                tcp_ms: outcome.connect_ms,
                tls_ms: outcome.tls_ms,
                first_byte_ms: outcome.first_byte_ms,
                status: outcome.status,
                fail,
                ..PhaseProbe::default()
            };
            (Some(phase_probe), Some(info))
        }
        None => (None, None),
    };

    let probe_ok = probe.as_ref().is_some_and(PhaseProbe::passed);
    let ok = (app.ok || probe_ok) && route.as_ref().is_none_or(|r| r.carries(route::API));
    let total_ms = total(probe.as_ref(), Some(&app));
    let mut check = TargetCheck {
        id: target.id,
        node: target.node.clone(),
        host: target.host.clone(),
        proxied: true,
        system: Default::default(),
        doh: None,
        dns: DnsState::Unchecked,
        probe,
        doh_probe: None,
        app: Some(app),
        ok,
        cells: [Tone::Pending; 4],
        total_ms,
        volume: None,
        route,
        vpn: vpn_info,
    };
    check.cells = verdict::cells(&check);
    check
}
