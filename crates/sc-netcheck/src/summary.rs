use sc_i18n::{Lang, text, text_with};
use sc_net::edge::IMAGES;
use sc_net::fail::{Fail, FailKind, Phase};

use crate::model::{AppProbe, DnsState, NetReport, TargetCheck, TargetId, VolumeProbe};
use crate::route::{API, SERVICES};

const KB: u64 = 1024;
const MB: u64 = 1024 * 1024;
const DOT: &str = " · ";

pub fn lines(report: &NetReport) -> Vec<String> {
    lines_in(report, Lang::En)
}

pub fn lines_in(report: &NetReport, lang: Lang) -> Vec<String> {
    vec![
        text_with(
            lang,
            "netcheck.summary_works",
            &[("items", &or_none(works(report, lang), lang))],
        ),
        text_with(
            lang,
            "netcheck.summary_fails",
            &[("items", &or_none(fails(report, lang), lang))],
        ),
        text_with(
            lang,
            "netcheck.summary_reachable",
            &[("items", &reachable(report))],
        ),
        text_with(
            lang,
            "netcheck.summary_app",
            &[("items", &app(report, lang))],
        ),
    ]
}

pub fn name(target: &TargetCheck) -> String {
    match (&target.node, target.id) {
        (Some(node), id) => format!("{} {node}", id.as_str()),
        (None, TargetId::Images | TargetId::SoundCloud) => format!("{} direct", target.id.as_str()),
        (None, id) => id.as_str().to_string(),
    }
}

pub fn speed(bytes_per_sec: u64) -> String {
    speed_in(bytes_per_sec, Lang::En)
}

pub fn speed_in(bytes_per_sec: u64, lang: Lang) -> String {
    if bytes_per_sec >= MB {
        let value = format!("{:.1}", bytes_per_sec as f64 / MB as f64);
        text_with(lang, "netcheck.summary_speed_mbps", &[("n", &value)])
    } else {
        let value = (bytes_per_sec / KB).to_string();
        text_with(lang, "netcheck.summary_speed_kbps", &[("n", &value)])
    }
}

pub fn why(target: &TargetCheck) -> Option<String> {
    why_in(target, Lang::En)
}

pub fn why_in(target: &TargetCheck, lang: Lang) -> Option<String> {
    if target.ok {
        return None;
    }
    let dns = match target.dns {
        DnsState::Failed => Some(text(lang, "netcheck.summary_dns_failed")),
        DnsState::Garbage => Some(text(lang, "netcheck.summary_dns_garbage")),
        DnsState::Spoofed => Some(text(lang, "netcheck.summary_dns_spoofed")),
        DnsState::Sane | DnsState::Unchecked => None,
    };
    let probe = target.probe.as_ref();
    let failure = probe
        .and_then(|probe| probe.fail.as_ref())
        .map(|fail| failure_in(fail, lang))
        .or_else(|| {
            probe
                .and_then(|probe| probe.status)
                .filter(|status| *status >= 500)
                .map(|status| format!("http {status}"))
        })
        .or_else(|| {
            target
                .app
                .as_ref()
                .filter(|app| !app.ok)
                .map(|app| answer_in(app, lang))
        })
        .or_else(|| {
            let route = target.route.as_ref()?;
            let api = route.services.iter().find(|service| service.service == API);
            Some(match api {
                Some(api) => text_with(
                    lang,
                    "netcheck.summary_relay_api_behind",
                    &[("detail", &answer_in(&api.probe, lang))],
                ),
                None => text(lang, "netcheck.summary_relay_api_missing"),
            })
        });
    let parts: Vec<String> = dns.into_iter().chain(failure).collect();
    Some(if parts.is_empty() {
        text(lang, "netcheck.summary_no_answer")
    } else {
        parts.join("; ")
    })
}

pub fn answer(app: &AppProbe) -> String {
    answer_in(app, Lang::En)
}

pub fn answer_in(app: &AppProbe, lang: Lang) -> String {
    match (&app.fail, app.status) {
        (Some(fail), _) => failure_in(fail, lang),
        (None, Some(status)) => format!("http {status}"),
        (None, None) => text(lang, "netcheck.summary_no_answer"),
    }
}

pub fn failure(fail: &Fail) -> String {
    failure_in(fail, Lang::En)
}

pub fn failure_in(fail: &Fail, lang: Lang) -> String {
    let phase = fail
        .phase
        .map(|phase| format!("{} ", phase.as_str()))
        .unwrap_or_default();
    let after = fail
        .after_ms
        .map(|ms| {
            let value = ms.to_string();
            text_with(lang, "netcheck.summary_after_ms", &[("ms", &value)])
        })
        .unwrap_or_default();
    let cause = match (fail.kind, fail.phase) {
        (FailKind::Reset | FailKind::Closed, Some(Phase::Tls | Phase::FirstByte))
        | (FailKind::Timeout, Some(Phase::Tls)) => text(lang, "netcheck.summary_cause_dpi"),
        (FailKind::TlsCert, _) => text(lang, "netcheck.summary_cause_cert"),
        _ => String::new(),
    };
    format!("{phase}{}{after}{cause}", words(fail.kind, lang))
}

fn words(kind: FailKind, lang: Lang) -> String {
    let key = match kind {
        FailKind::Dns => "netcheck.summary_fail_dns",
        FailKind::DnsBogus => "netcheck.summary_fail_dns_bogus",
        FailKind::Timeout => "netcheck.summary_fail_timeout",
        FailKind::Refused => "netcheck.summary_fail_refused",
        FailKind::Unreachable => "netcheck.summary_fail_unreachable",
        FailKind::Reset => "netcheck.summary_fail_reset",
        FailKind::Closed => "netcheck.summary_fail_closed",
        FailKind::TlsCert => "netcheck.summary_fail_tls_cert",
        FailKind::Tls => "netcheck.summary_fail_tls",
        FailKind::Status => "netcheck.summary_fail_status",
        FailKind::Body => "netcheck.summary_fail_body",
        FailKind::Other => "netcheck.summary_fail_other",
    };
    text(lang, key)
}

pub fn volume_trouble(volume: &VolumeProbe) -> Option<String> {
    volume_trouble_in(volume, Lang::En)
}

pub fn volume_trouble_in(volume: &VolumeProbe, lang: Lang) -> Option<String> {
    let kb = (volume.bytes / KB).to_string();
    if volume.cut {
        let key = if volume.shape == "blackhole" {
            "netcheck.summary_vol_stalls"
        } else {
            "netcheck.summary_vol_cut"
        };
        return Some(text_with(lang, key, &[("kb", &kb)]));
    }
    match volume.shape.as_str() {
        "clear" => None,
        "slow" => Some(text_with(
            lang,
            "netcheck.summary_vol_slow",
            &[("speed", &speed_in(volume.speed, lang))],
        )),
        "dead" => Some(text(lang, "netcheck.summary_vol_dead")),
        shape => Some(text_with(
            lang,
            "netcheck.summary_vol_other",
            &[("shape", shape), ("kb", &kb)],
        )),
    }
}

fn works(report: &NetReport, lang: Lang) -> Vec<String> {
    report
        .targets
        .iter()
        .filter(|target| target.ok)
        .map(|target| {
            let pace = match &target.volume {
                Some(volume) if volume.speed > 0 => speed_in(volume.speed, lang),
                _ => target
                    .total_ms
                    .map_or_else(|| "ok".to_string(), |ms| format!("{ms} ms")),
            };
            format!("{} {pace}", name(target))
        })
        .collect()
}

fn fails(report: &NetReport, lang: Lang) -> Vec<String> {
    let mut found = Vec::new();
    for target in &report.targets {
        if let Some(why) = why_in(target, lang) {
            found.push(format!("{}: {why}", name(target)));
            continue;
        }
        if let Some(trouble) = target
            .volume
            .as_ref()
            .and_then(|volume| volume_trouble_in(volume, lang))
        {
            found.push(format!("{} download: {trouble}", name(target)));
        }
        let Some(route) = &target.route else { continue };
        for service in route.services.iter().filter(|service| !service.probe.ok) {
            found.push(format!(
                "{} via {}: {}",
                service.service,
                target.node.as_deref().unwrap_or("-"),
                answer_in(&service.probe, lang)
            ));
        }
    }
    found
}

fn reachable(report: &NetReport) -> String {
    SERVICES
        .iter()
        .map(|service| {
            let through: Vec<&str> = report
                .targets
                .iter()
                .filter(|target| target.carries(service.label))
                .filter_map(|target| target.node.as_deref())
                .collect();
            let through = if through.is_empty() {
                "NONE".to_string()
            } else {
                through.join(",")
            };
            format!("{} {through}", service.label)
        })
        .collect::<Vec<_>>()
        .join(DOT)
}

fn app(report: &NetReport, lang: Lang) -> String {
    let mut parts = Vec::new();
    match report.edge.pool.first() {
        Some(first) => parts.push(format!(
            "relays {} ({first} first)",
            report.edge.pool.join(",")
        )),
        None => parts.push(sc_i18n::text(lang, "netcheck.summary_no_relay_pool")),
    }
    let fastest = report
        .targets
        .iter()
        .filter(|target| target.id == TargetId::Relay)
        .filter_map(|target| Some((target.node.as_deref()?, target.volume.as_ref()?.speed)))
        .filter(|(_, speed)| *speed > 0)
        .max_by_key(|(_, speed)| *speed);
    if let Some((node, bytes)) = fastest {
        parts.push(format!("fastest {node} {}", speed_in(bytes, lang)));
    }
    let images_pinned = report.edge.pins.iter().any(|(origin, _)| origin == IMAGES);
    parts.push(if images_pinned {
        text(lang, "netcheck.summary_images_via_relays")
    } else {
        text(lang, "netcheck.summary_images_direct")
    });
    if !report.edge.pro.is_empty() {
        parts.push(format!("pro for {}", report.edge.pro.join(",")));
    }
    parts.push(format!("call {}", report.call.as_deref().unwrap_or("-")));
    parts.join(DOT)
}

fn or_none(items: Vec<String>, lang: Lang) -> String {
    if items.is_empty() {
        text(lang, "netcheck.report_none")
    } else {
        items.join(DOT)
    }
}

#[cfg(test)]
#[path = "summary_tests.rs"]
mod tests;
