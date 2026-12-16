mod dns;
mod hint;

pub use dns::{disjoint, dns_state, sane};
pub use hint::{cells, hint};

use sc_net::fail::FailKind;
use sc_net::health::link::Shape;

use crate::model::{
    DnsState, Internet, RelayRoute, Remote, TargetCheck, TargetId, Verdict, VolumeProbe,
};
use crate::route::{API, SERVICES};

pub fn verdict(targets: &[TargetCheck], internet: Internet, remote: Remote) -> Verdict {
    let ours = ours(targets);
    if ours.is_empty() {
        return Verdict::Unknown;
    }
    let through = |id: TargetId, service: &str| {
        ours.iter()
            .any(|target| target.id == id && target.carries(service))
    };
    let working = SERVICES
        .iter()
        .all(|service| through(TargetId::Relay, service.label));
    if working && ours.iter().any(answered_wrong) {
        return Verdict::Dns;
    }
    let whole = |target: &TargetCheck| {
        target.ok && target.route.as_ref().is_none_or(RelayRoute::carries_all)
    };
    if ours.iter().all(whole) {
        return Verdict::Ok;
    }
    if working {
        return Verdict::BackupDown;
    }
    if internet == Internet::Offline {
        return Verdict::Offline;
    }
    if ours
        .iter()
        .any(|target| matches!(target.dns, DnsState::Garbage | DnsState::Spoofed))
    {
        return Verdict::Dns;
    }
    if ours.iter().any(certificate_swapped) {
        return Verdict::Cert;
    }
    if remote == Remote::Down {
        return Verdict::Down;
    }
    if through(TargetId::Relay, API) {
        return Verdict::Partial;
    }
    if through(TargetId::Pro, API) {
        return Verdict::RelayOnly;
    }
    tally(&ours)
}

pub(super) fn ours(targets: &[TargetCheck]) -> Vec<TargetCheck> {
    targets
        .iter()
        .filter(|target| {
            matches!(
                target.id,
                TargetId::Relay | TargetId::Pro | TargetId::Images
            )
        })
        .cloned()
        .collect()
}

pub fn with_volume(verdict: Verdict, volume: Option<&VolumeProbe>) -> Verdict {
    let cut = volume.is_some_and(|volume| volume.cut);
    match verdict {
        Verdict::Ok | Verdict::BackupDown if cut => Verdict::Cut,
        other => other,
    }
}

pub fn nothing_carries(verdict: Verdict, relay_volume: &[VolumeProbe]) -> bool {
    match verdict {
        Verdict::Cut => !relay_volume.is_empty() && relay_volume.iter().all(|volume| volume.cut),
        Verdict::Reset | Verdict::Timeout => true,
        _ => false,
    }
}

pub fn relays_lag(relay_volume: &[VolumeProbe]) -> bool {
    !relay_volume.is_empty()
        && relay_volume
            .iter()
            .all(|volume| volume.shape != Shape::Clear.as_str())
}

pub(super) fn tally(targets: &[TargetCheck]) -> Verdict {
    let (mut reset, mut timeout, mut status, mut dns) = (0, 0, 0, 0);
    for kind in targets.iter().filter_map(failure_kind) {
        match kind {
            FailKind::Reset | FailKind::Closed | FailKind::Refused | FailKind::Tls => reset += 1,
            FailKind::Timeout | FailKind::Unreachable => timeout += 1,
            FailKind::Status => status += 1,
            FailKind::Dns | FailKind::DnsBogus => dns += 1,
            FailKind::TlsCert | FailKind::Body | FailKind::Other => {}
        }
    }
    if reset > 0 && reset >= timeout {
        Verdict::Reset
    } else if timeout > 0 {
        Verdict::Timeout
    } else if status > 0 {
        Verdict::Down
    } else if dns > 0 {
        Verdict::DnsFailed
    } else {
        Verdict::Unknown
    }
}

fn answered_wrong(target: &TargetCheck) -> bool {
    match target.dns {
        DnsState::Spoofed => true,
        DnsState::Garbage => target
            .system
            .fail
            .as_ref()
            .is_none_or(|fail| fail.kind != FailKind::Timeout),
        DnsState::Sane | DnsState::Failed | DnsState::Unchecked => false,
    }
}

fn server_error(status: Option<u16>) -> bool {
    status.is_some_and(|status| status >= 500)
}

pub fn failure_kind(target: &TargetCheck) -> Option<FailKind> {
    if target.ok {
        return None;
    }
    let app = target.app.as_ref().and_then(|app| {
        app.fail
            .as_ref()
            .map(|fail| fail.kind)
            .or_else(|| server_error(app.status).then_some(FailKind::Status))
    });
    let probe = target.probe.as_ref().and_then(|probe| {
        probe
            .fail
            .as_ref()
            .map(|fail| fail.kind)
            .or_else(|| server_error(probe.status).then_some(FailKind::Status))
    });
    let behind = target
        .route
        .as_ref()
        .and_then(|route| route.services.iter().find(|service| service.service == API))
        .filter(|service| !service.probe.ok)
        .and_then(|service| {
            service
                .probe
                .fail
                .as_ref()
                .map(|fail| fail.kind)
                .or_else(|| server_error(service.probe.status).then_some(FailKind::Status))
        });
    match (app, probe) {
        (Some(FailKind::Other) | None, Some(probe)) => Some(probe),
        (None, None) => behind,
        (app, _) => app,
    }
}

fn certificate_swapped(target: &TargetCheck) -> bool {
    let probes = [&target.probe, &target.doh_probe];
    let probed = probes
        .iter()
        .filter_map(|probe| probe.as_ref())
        .any(|probe| {
            probe
                .fail
                .as_ref()
                .is_some_and(|fail| fail.kind == FailKind::TlsCert)
        });
    let app = target
        .app
        .as_ref()
        .and_then(|app| app.fail.as_ref())
        .is_some_and(|fail| fail.kind == FailKind::TlsCert);
    probed || app
}

#[cfg(test)]
#[path = "../verdict_tests.rs"]
mod tests;
