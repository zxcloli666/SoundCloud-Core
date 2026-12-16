use std::net::IpAddr;
use std::time::Duration;

use super::Found;
use crate::dns::{DnsError, Scope, wire};
use crate::fail::FailKind;

const MAX_DOH_ADDRS: usize = 2;

pub(super) enum Judgement {
    Sane(Vec<IpAddr>),
    Garbage { definitive: bool },
    Truth,
}

pub(super) fn judge(scope: Scope, known: bool, system: &Found) -> Judgement {
    match system {
        Ok(addrs) if !addrs.is_empty() => {
            let usable = usable(scope, addrs);
            if usable.is_empty() {
                Judgement::Garbage { definitive: true }
            } else {
                Judgement::Sane(usable)
            }
        }
        Ok(_) if known => Judgement::Garbage { definitive: true },
        Err(fail) if known || (fail.kind == FailKind::Timeout && scope == Scope::Ours) => {
            Judgement::Garbage { definitive: false }
        }
        _ => Judgement::Truth,
    }
}

pub(in crate::dns) fn usable(scope: Scope, addrs: &[IpAddr]) -> Vec<IpAddr> {
    let garbage = |ip: IpAddr| match scope {
        Scope::Ours => wire::garbage(ip),
        Scope::Local | Scope::Foreign => ip.is_unspecified() || wire::SINKHOLES.contains(&ip),
    };
    addrs.iter().copied().filter(|ip| !garbage(*ip)).collect()
}

pub(in crate::dns) fn capped(mut addrs: Vec<IpAddr>) -> Vec<IpAddr> {
    addrs.truncate(MAX_DOH_ADDRS);
    addrs
}

pub(in crate::dns) fn listed(addrs: &[IpAddr]) -> String {
    if addrs.is_empty() {
        return "no address".to_string();
    }
    addrs
        .iter()
        .map(IpAddr::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn described(system: &Found) -> String {
    match system {
        Ok(addrs) => listed(addrs),
        Err(fail) => fail.to_string(),
    }
}

pub(super) fn millis(span: Duration) -> u32 {
    u32::try_from(span.as_millis()).unwrap_or(u32::MAX)
}

pub(super) fn dns_error(host: &str, kind: FailKind, reason: String) -> DnsError {
    DnsError {
        kind,
        host: host.to_string(),
        reason,
    }
}
