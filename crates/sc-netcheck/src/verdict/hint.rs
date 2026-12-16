use sc_net::fail::Phase;

use super::{ours, tally};
use crate::model::{DnsState, EnvInfo, Hint, PhaseProbe, ServiceInfo, TargetCheck, Tone, Verdict};
use crate::probe::uses_ts_fooling;

const TS_CONFIG_KEYS: [&str; 2] = ["NFQWS_OPT", "NFQWS2_OPT"];
const TIMESTAMPS_OFF: [&str; 3] = ["disabled", "allowed", "default"];

fn active_dpi(env: &EnvInfo) -> bool {
    !env.dpi.is_empty() || env.services.iter().any(ServiceInfo::is_running)
}

pub fn hint(verdict: Verdict, env: Option<&EnvInfo>, targets: &[TargetCheck]) -> Hint {
    if verdict == Verdict::Cut && env.is_some_and(active_dpi) {
        return Hint::ZapretCut;
    }
    let blocked = match verdict {
        Verdict::Reset | Verdict::Timeout | Verdict::RelayOnly => true,
        Verdict::Offline => matches!(tally(&ours(targets)), Verdict::Reset | Verdict::Timeout),
        _ => false,
    };
    if !blocked {
        return Hint::None;
    }
    let Some(env) = env.filter(|env| active_dpi(env)) else {
        return Hint::None;
    };
    if ts_strategy(env) && timestamps_off(env, targets) {
        Hint::ZapretTimestamps
    } else {
        Hint::Zapret
    }
}

fn ts_strategy(env: &EnvInfo) -> bool {
    let args = env.dpi.iter().filter_map(|tool| tool.args.as_deref());
    let services = env
        .services
        .iter()
        .flat_map(|service| [service.image.as_deref(), service.strategy.as_deref()])
        .flatten();
    let config = env.zapret_config.iter().flat_map(|config| {
        TS_CONFIG_KEYS
            .iter()
            .filter_map(|key| config.values.get(*key).map(String::as_str))
    });
    args.chain(services).chain(config).any(uses_ts_fooling)
}

fn timestamps_off(env: &EnvInfo, targets: &[TargetCheck]) -> bool {
    let seen: Vec<bool> = targets
        .iter()
        .flat_map(|target| [&target.probe, &target.doh_probe])
        .filter_map(|probe| probe.as_ref()?.tcp_timestamps)
        .collect();
    if seen.contains(&true) {
        return false;
    }
    let configured_off = env
        .tcp_timestamps
        .as_deref()
        .is_some_and(|value| TIMESTAMPS_OFF.contains(&value));
    configured_off || seen.contains(&false)
}

pub fn cells(check: &TargetCheck) -> [Tone; 4] {
    let dns = match check.dns {
        DnsState::Sane => Tone::Ok,
        DnsState::Garbage | DnsState::Spoofed => Tone::Warn,
        DnsState::Failed => Tone::Fail,
        DnsState::Unchecked => Tone::Skip,
    };
    let app_ok = check.app.as_ref().map(|app| app.ok);
    let app_tone = match app_ok {
        Some(true) => Tone::Ok,
        Some(false) => Tone::Fail,
        None => Tone::Skip,
    };
    if check.proxied {
        return [dns, Tone::Skip, Tone::Skip, app_tone];
    }
    let Some(probe) = &check.probe else {
        return [dns, Tone::Skip, Tone::Skip, app_tone];
    };
    [
        dns,
        tcp_tone(probe),
        tls_tone(probe),
        http_tone(probe, app_ok),
    ]
}

fn failed_in(probe: &PhaseProbe, phase: Phase) -> bool {
    probe.fail.as_ref().and_then(|fail| fail.phase) == Some(phase)
}

fn tcp_tone(probe: &PhaseProbe) -> Tone {
    if probe.tcp_ms.is_some() {
        Tone::Ok
    } else if failed_in(probe, Phase::Tcp) {
        Tone::Fail
    } else {
        Tone::Skip
    }
}

fn tls_tone(probe: &PhaseProbe) -> Tone {
    if probe.tls_ms.is_some() {
        Tone::Ok
    } else if failed_in(probe, Phase::Tls) {
        Tone::Fail
    } else {
        Tone::Skip
    }
}

fn http_tone(probe: &PhaseProbe, app_ok: Option<bool>) -> Tone {
    match probe.status {
        Some(status) if status >= 500 => Tone::Warn,
        Some(_) if app_ok == Some(false) => Tone::Warn,
        Some(_) => Tone::Ok,
        None if app_ok == Some(true) => Tone::Ok,
        None if failed_in(probe, Phase::FirstByte) => Tone::Fail,
        None => Tone::Skip,
    }
}
