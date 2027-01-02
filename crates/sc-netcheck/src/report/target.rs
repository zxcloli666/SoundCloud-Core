use std::net::IpAddr;

use sc_i18n::Lang;
use sc_net::fail::{Fail, Phase};

use super::DOT;
use super::lines::listed;
use crate::model::{
    AppProbe, DnsAnswer, DnsState, PhaseProbe, ServiceRoute, TargetCheck, Upstream, UpstreamState,
};
use crate::summary;

pub(super) fn target_line(target: &TargetCheck, lang: Lang) -> String {
    let mut parts = target_parts(target, " ");
    if let Some(why) = summary::why_in(target, lang) {
        parts.push(format!("why: {why}"));
    }
    format!(
        "{:<15} {:<30} {:<4} {}",
        summary::name(target),
        target.host,
        if target.ok { "ok" } else { "FAIL" },
        parts.join(DOT)
    )
}

pub(super) fn target_parts(target: &TargetCheck, sep: &str) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(vpn) = &target.vpn {
        parts.push(format!(
            "vpn{sep}{}/{} ({}/{})",
            vpn.profile_name, vpn.server_name, vpn.transport, vpn.security
        ));
    }
    if target.proxied {
        parts.push("via proxy".to_string());
    }
    parts.push(format!("sys{sep}{}", answer(&target.system)));
    parts.push(format!(
        "doh{sep}{}",
        target.doh.as_ref().map_or_else(|| "-".to_string(), answer)
    ));
    if target.dns != DnsState::Sane {
        parts.push(format!("dns{sep}{}", dns_state(target.dns)));
    }
    if let Some(probe) = &target.probe {
        parts.push(format!(
            "tcp{sep}{}",
            phase(probe, Phase::Tcp, probe.tcp_ms)
        ));
        parts.push(format!(
            "tls{sep}{}",
            phase(probe, Phase::Tls, probe.tls_ms)
        ));
        parts.push(format!("http{sep}{}", http(probe)));
        if let Some(issuer) = &probe.cert_issuer {
            parts.push(format!("cert{sep}\"{issuer}\""));
        }
        if probe.tcp_timestamps == Some(false) {
            parts.push(format!("ts{sep}off"));
        }
        if let Some(retrans) = probe.syn_retrans.filter(|count| *count > 0) {
            parts.push(format!("syn-retrans{sep}{retrans}"));
        }
    }
    if let Some(probe) = &target.doh_probe {
        parts.push(format!("doh-ip{sep}{}", outcome(probe)));
    }
    if let Some(app) = &target.app {
        parts.push(format!("app{sep}{}", app_outcome(app)));
    }
    if let Some(volume) = &target.volume {
        let state = if volume.cut {
            "cut"
        } else {
            volume.shape.as_str()
        };
        let mut part = format!("vol{sep}{state} {}KB/{}ms", volume.bytes / 1024, volume.ms);
        if volume.speed > 0 {
            part.push_str(&format!(
                " {}",
                summary::speed(volume.speed).replace(' ', "")
            ));
        }
        parts.push(part);
    }
    if let Some(route) = &target.route {
        if !route.services.is_empty() {
            parts.push(format!("via{sep}{}", services(&route.services)));
        }
        if !route.upstreams.is_empty() {
            parts.push(format!("sees{sep}{}", upstreams(&route.upstreams)));
        }
    }
    parts
}

fn services(services: &[ServiceRoute]) -> String {
    services
        .iter()
        .map(|service| {
            let outcome = if service.probe.ok && service.state == UpstreamState::Backup {
                format!("{} backup", app_outcome(&service.probe))
            } else {
                app_outcome(&service.probe)
            };
            format!("{}:{}", service.service, outcome.replace(' ', "-"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn upstreams(upstreams: &[Upstream]) -> String {
    let state = |state: UpstreamState| match state {
        UpstreamState::Ok => "ok",
        UpstreamState::Backup => "backup",
        UpstreamState::Down => "down",
    };
    upstreams
        .iter()
        .map(|upstream| format!("{}:{}", upstream.origin, state(upstream.state)))
        .collect::<Vec<_>>()
        .join(",")
}

fn answer(answer: &DnsAnswer) -> String {
    match &answer.fail {
        Some(fail) => fail.kind.as_str().to_string(),
        None if answer.addrs.is_empty() => "none".to_string(),
        None => listed(answer.addrs.iter().map(IpAddr::to_string).collect()),
    }
}

fn dns_state(state: DnsState) -> &'static str {
    match state {
        DnsState::Sane => "sane",
        DnsState::Garbage => "garbage",
        DnsState::Spoofed => "spoofed",
        DnsState::Failed => "failed",
        DnsState::Unchecked => "unchecked",
    }
}

fn failure(fail: &Fail) -> String {
    match fail.after_ms {
        Some(ms) => format!("{}@{ms}ms", fail.kind.as_str()),
        None => fail.kind.as_str().to_string(),
    }
}

fn phase(probe: &PhaseProbe, phase: Phase, ms: Option<u32>) -> String {
    if let Some(ms) = ms {
        return format!("{ms}ms");
    }
    match &probe.fail {
        Some(fail) if fail.phase == Some(phase) => failure(fail),
        _ => "-".to_string(),
    }
}

fn http(probe: &PhaseProbe) -> String {
    match (probe.status, probe.first_byte_ms) {
        (Some(status), Some(ms)) => format!("{status}/{ms}ms"),
        (None, Some(ms)) => format!("?/{ms}ms"),
        _ => phase(probe, Phase::FirstByte, None),
    }
}

fn outcome(probe: &PhaseProbe) -> String {
    match &probe.fail {
        Some(fail) => failure(fail),
        None if probe.passed() => "ok".to_string(),
        None => probe
            .status
            .map_or_else(|| "-".to_string(), |status| status.to_string()),
    }
}

fn app_outcome(app: &AppProbe) -> String {
    match (&app.fail, app.status) {
        (Some(fail), _) => failure(fail),
        (None, Some(status)) => match app.ms {
            Some(ms) => format!("{status}/{ms}ms"),
            None => status.to_string(),
        },
        (None, None) => "-".to_string(),
    }
}
