use sc_net::dns;

use crate::model::{DnsAnswer, DnsState};

pub fn dns_state(
    system: &DnsAnswer,
    doh: Option<&DnsAnswer>,
    system_probe_ok: Option<bool>,
    doh_probe_ok: Option<bool>,
) -> DnsState {
    let doh_addrs = doh
        .map(|answer| answer.addrs.as_slice())
        .unwrap_or_default();
    if !sane(system) {
        return if doh_addrs.is_empty() {
            DnsState::Failed
        } else {
            DnsState::Garbage
        };
    }
    let spoofed =
        disjoint(system, doh) && system_probe_ok == Some(false) && doh_probe_ok == Some(true);
    if spoofed {
        DnsState::Spoofed
    } else {
        DnsState::Sane
    }
}

pub fn sane(answer: &DnsAnswer) -> bool {
    answer.fail.is_none() && answer.addrs.iter().any(|ip| !dns::garbage(*ip))
}

pub fn disjoint(system: &DnsAnswer, doh: Option<&DnsAnswer>) -> bool {
    let Some(doh) = doh else {
        return false;
    };
    !system.addrs.is_empty()
        && !doh.addrs.is_empty()
        && !system.addrs.iter().any(|ip| dns::tunnelled(*ip))
        && !system.addrs.iter().any(|ip| doh.addrs.contains(ip))
}
