use sc_i18n::{Lang, text, text_with};
use sc_net::fail::{Fail, FailKind};

use super::Column;
use crate::model::{DnsAnswer, DnsState, PhaseProbe, TargetCheck, Tone};

const SHOWN_ADDRS: usize = 2;
const PHASE_BUDGET_MS: u32 = 5_000;

fn addrs(answer: Option<&DnsAnswer>) -> String {
    let Some(answer) = answer else {
        return String::new();
    };
    answer
        .addrs
        .iter()
        .take(SHOWN_ADDRS)
        .map(std::net::IpAddr::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn seconds(ms: Option<u32>) -> u32 {
    let raw = f64::from(ms.unwrap_or(PHASE_BUDGET_MS)) / 1000.0;
    (raw.round() as u32).max(1)
}

fn dns_detail(lang: Lang, target: &TargetCheck) -> String {
    let doh = addrs(target.doh.as_ref());
    match target.dns {
        DnsState::Sane => {
            let shown = addrs(Some(&target.system));
            if shown.is_empty() {
                text(lang, "netcheck.detail_skip")
            } else {
                shown
            }
        }
        DnsState::Spoofed => text_with(
            lang,
            "netcheck.detail_dns_mismatch",
            &[("system", &addrs(Some(&target.system))), ("doh", &doh)],
        ),
        DnsState::Garbage => {
            if let Some(first) = target.system.addrs.first() {
                let ip = first.to_string();
                text_with(lang, "netcheck.detail_dns_bogus", &[("ip", &ip)])
            } else {
                let fail = text(lang, "netcheck.detail_dns_fail");
                text_with(
                    lang,
                    "netcheck.detail_dns_mismatch",
                    &[("system", &fail), ("doh", &doh)],
                )
            }
        }
        DnsState::Failed => text(lang, "netcheck.detail_dns_fail"),
        DnsState::Unchecked => text(
            lang,
            if target.proxied {
                "netcheck.detail_proxy"
            } else {
                "netcheck.detail_skip"
            },
        ),
    }
}

fn fail_detail(lang: Lang, fail: &Fail, issuer: Option<&str>, spent_ms: Option<u32>) -> String {
    let ms = fail.after_ms.or(spent_ms);
    match fail.kind {
        FailKind::Reset => match ms {
            Some(ms) => text_with(lang, "netcheck.detail_reset", &[("ms", &ms.to_string())]),
            None => text(lang, "netcheck.detail_reset_plain"),
        },
        FailKind::Closed => match ms {
            Some(ms) => text_with(lang, "netcheck.detail_closed", &[("ms", &ms.to_string())]),
            None => text(lang, "netcheck.detail_closed_plain"),
        },
        FailKind::Timeout => text_with(
            lang,
            "netcheck.detail_timeout",
            &[("s", &seconds(ms).to_string())],
        ),
        FailKind::Refused => text(lang, "netcheck.detail_refused"),
        FailKind::Unreachable => text(lang, "netcheck.detail_unreachable"),
        FailKind::TlsCert => match issuer {
            Some(issuer) if !issuer.is_empty() => {
                text_with(lang, "netcheck.detail_cert", &[("issuer", issuer)])
            }
            _ => text(lang, "netcheck.detail_cert_plain"),
        },
        FailKind::Tls => text(lang, "netcheck.detail_tls"),
        FailKind::Dns | FailKind::DnsBogus => text(lang, "netcheck.detail_dns_fail"),
        FailKind::Status | FailKind::Body | FailKind::Other => text(lang, "netcheck.detail_other"),
    }
}

fn probe_fail(lang: Lang, probe: Option<&PhaseProbe>) -> Option<String> {
    let probe = probe?;
    let fail = probe.fail.as_ref()?;
    Some(fail_detail(lang, fail, probe.cert_issuer.as_deref(), None))
}

fn phase_detail(lang: Lang, col: Column, probe: Option<&PhaseProbe>) -> String {
    let ms = match col {
        Column::Tcp => probe.and_then(|probe| probe.tcp_ms),
        Column::Tls => probe.and_then(|probe| probe.tls_ms),
        _ => None,
    };
    if let Some(ms) = ms {
        return text_with(lang, "netcheck.detail_ms", &[("ms", &ms.to_string())]);
    }
    probe_fail(lang, probe).unwrap_or_else(|| text(lang, "netcheck.detail_other"))
}

fn http_ok(lang: Lang, target: &TargetCheck) -> String {
    let ms = target
        .probe
        .as_ref()
        .and_then(|probe| probe.first_byte_ms)
        .or_else(|| target.app.as_ref().and_then(|app| app.ms));
    match ms {
        Some(ms) => text_with(lang, "netcheck.detail_ms", &[("ms", &ms.to_string())]),
        None => text(lang, "netcheck.detail_other"),
    }
}

fn http_failed(lang: Lang, target: &TargetCheck) -> String {
    if let Some(from_probe) = probe_fail(lang, target.probe.as_ref()) {
        return from_probe;
    }
    if let Some(app) = &target.app {
        if let Some(fail) = &app.fail {
            let issuer = target
                .probe
                .as_ref()
                .and_then(|probe| probe.cert_issuer.as_deref());
            return fail_detail(lang, fail, issuer, app.ms);
        }
        if let Some(status) = app.status {
            return text_with(
                lang,
                "netcheck.detail_status",
                &[("status", &status.to_string())],
            );
        }
    }
    text(lang, "netcheck.detail_other")
}

fn http_detail(lang: Lang, tone: Tone, target: &TargetCheck) -> String {
    if tone == Tone::Ok {
        return http_ok(lang, target);
    }
    if tone == Tone::Fail {
        return http_failed(lang, target);
    }
    if let Some(status) = target
        .probe
        .as_ref()
        .and_then(|probe| probe.status)
        .filter(|status| *status >= 500)
    {
        return text_with(
            lang,
            "netcheck.detail_status",
            &[("status", &status.to_string())],
        );
    }
    text(lang, "netcheck.detail_app_failed")
}

fn detail(lang: Lang, col: Column, tone: Tone, target: &TargetCheck) -> String {
    if col == Column::Dns {
        return dns_detail(lang, target);
    }
    if tone == Tone::Skip {
        let proxied = target.proxied && col != Column::Http;
        return text(
            lang,
            if proxied {
                "netcheck.detail_proxy"
            } else {
                "netcheck.detail_skip"
            },
        );
    }
    if col == Column::Http {
        return http_detail(lang, tone, target);
    }
    phase_detail(lang, col, target.probe.as_ref())
}

pub fn cell_title(lang: Lang, col: Column, target: &TargetCheck) -> String {
    let label = text(lang, col.key());
    let tone = target.cells[col.index()];
    if tone == Tone::Pending {
        label
    } else {
        format!("{label}: {}", detail(lang, col, tone, target))
    }
}
