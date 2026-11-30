use sc_i18n::{Lang, text, text_with};
use sc_net::fail::{Fail, FailKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{DnsAnswer, DnsState, PhaseProbe, TargetCheck, TargetId, Tone, Verdict};

const SHOWN_ADDRS: usize = 2;
const KB: u64 = 1024;
const MB: u64 = KB * KB;
const PHASE_BUDGET_MS: u32 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Os {
    Windows,
    Mac,
    Linux,
    Android,
    Ios,
}

impl Os {
    pub fn current() -> Self {
        Self::parse(std::env::consts::OS)
    }

    pub fn parse(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "windows" => Self::Windows,
            "macos" | "mac" | "darwin" => Self::Mac,
            "android" => Self::Android,
            "ios" => Self::Ios,
            _ => Self::Linux,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Column {
    Dns,
    Tcp,
    Tls,
    Http,
}

pub const COLUMNS: [Column; 4] = [Column::Dns, Column::Tcp, Column::Tls, Column::Http];

impl Column {
    fn index(self) -> usize {
        match self {
            Self::Dns => 0,
            Self::Tcp => 1,
            Self::Tls => 2,
            Self::Http => 3,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Dns => "netcheck.col_dns",
            Self::Tcp => "netcheck.col_tcp",
            Self::Tls => "netcheck.col_tls",
            Self::Http => "netcheck.col_http",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum ManualAction {
    Copy,
    Open,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ManualStep {
    pub text: String,
    pub action: ManualAction,
}

pub fn show_manual(verdict: Verdict) -> bool {
    matches!(
        verdict,
        Verdict::Dns
            | Verdict::DnsFailed
            | Verdict::Reset
            | Verdict::Timeout
            | Verdict::Cert
            | Verdict::Offline
            | Verdict::Unknown
    )
}

pub fn manual_steps(os: Os, host: &str) -> Vec<ManualStep> {
    let curl = if os == Os::Windows {
        "curl.exe"
    } else {
        "curl"
    };
    let url = format!("https://{host}/health");
    vec![
        ManualStep {
            text: format!("{curl} -v -m 15 {url}"),
            action: ManualAction::Copy,
        },
        ManualStep {
            text: format!("nslookup {host}; nslookup {host} 1.1.1.1"),
            action: ManualAction::Copy,
        },
        ManualStep {
            text: url,
            action: ManualAction::Open,
        },
    ]
}

pub fn fix_command(os: Os) -> Option<&'static str> {
    match os {
        Os::Windows => Some("netsh interface tcp set global timestamps=enabled"),
        Os::Linux => Some("sudo sysctl -w net.ipv4.tcp_timestamps=1"),
        Os::Mac | Os::Android | Os::Ios => None,
    }
}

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

pub fn speed_text(lang: Lang, bytes_per_sec: u64) -> String {
    if bytes_per_sec >= MB {
        let n = format!("{:.1}", bytes_per_sec as f64 / MB as f64);
        text_with(lang, "netcheck.detail_mbps", &[("n", &n)])
    } else {
        let n = ((bytes_per_sec as f64 / KB as f64).round() as u64).to_string();
        text_with(lang, "netcheck.detail_kbps", &[("n", &n)])
    }
}

pub fn volume_tone(target: &TargetCheck) -> Tone {
    if target.cells[0] == Tone::Pending {
        return Tone::Pending;
    }
    let Some(volume) = &target.volume else {
        return Tone::Skip;
    };
    if volume.cut {
        return Tone::Fail;
    }
    if volume.shape == "clear" || volume.shape == "slow" {
        Tone::Ok
    } else {
        Tone::Skip
    }
}

fn volume_detail(lang: Lang, tone: Tone, target: &TargetCheck) -> String {
    let Some(volume) = &target.volume else {
        return text(lang, "netcheck.detail_skip");
    };
    if tone == Tone::Skip {
        return text(lang, "netcheck.detail_skip");
    }
    let kb = (volume.bytes / KB).to_string();
    if tone == Tone::Fail {
        return text_with(lang, "netcheck.detail_vol_cut", &[("kb", &kb)]);
    }
    let key = if target.id == TargetId::Pro {
        "netcheck.detail_vol_pieces"
    } else {
        "netcheck.detail_vol_whole"
    };
    let whole = text_with(lang, key, &[("ms", &volume.ms.to_string()), ("kb", &kb)]);
    if volume.speed > 0 {
        format!("{whole}, {}", speed_text(lang, volume.speed))
    } else {
        whole
    }
}

pub fn volume_title(lang: Lang, target: &TargetCheck) -> String {
    let label = text(lang, "netcheck.col_vol");
    let tone = volume_tone(target);
    if tone == Tone::Pending {
        label
    } else {
        format!("{label}: {}", volume_detail(lang, tone, target))
    }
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

#[cfg(test)]
mod tests {
    use sc_i18n::Lang;
    use sc_net::fail::{Fail, FailKind, Phase};

    use super::{
        Column, ManualAction, Os, cell_title, fix_command, manual_steps, show_manual, speed_text,
        volume_title, volume_tone,
    };
    use crate::fixture::troubled;
    use crate::model::{TargetCheck, TargetId, Tone, Verdict, VolumeProbe};

    #[test]
    fn manual_steps_and_fix_commands_follow_os() {
        let win = manual_steps(Os::Windows, "r1.relay.scnative.dev");
        assert_eq!(
            win[0].text,
            "curl.exe -v -m 15 https://r1.relay.scnative.dev/health"
        );
        assert_eq!(win[0].action, ManualAction::Copy);
        assert_eq!(win[2].action, ManualAction::Open);
        let mac = manual_steps(Os::Mac, "r1.relay.scnative.dev");
        assert_eq!(
            mac[0].text,
            "curl -v -m 15 https://r1.relay.scnative.dev/health"
        );

        assert_eq!(
            fix_command(Os::Windows),
            Some("netsh interface tcp set global timestamps=enabled")
        );
        assert_eq!(
            fix_command(Os::Linux),
            Some("sudo sysctl -w net.ipv4.tcp_timestamps=1")
        );
        assert_eq!(fix_command(Os::Mac), None);
        assert_eq!(fix_command(Os::Android), None);
        assert_eq!(fix_command(Os::Ios), None);

        assert!(show_manual(Verdict::Reset));
        assert!(show_manual(Verdict::Offline));
        assert!(!show_manual(Verdict::Ok));
        assert!(!show_manual(Verdict::Cut));
    }

    #[test]
    fn cell_and_volume_titles_localize_in_all_languages() {
        let report = troubled();
        let target = &report.targets[0];
        assert_eq!(
            cell_title(Lang::En, Column::Tls, target),
            "TLS: reset after 12 ms"
        );
        assert_eq!(
            cell_title(Lang::Ru, Column::Tls, target),
            "TLS: сброс через 12 мс"
        );
        assert_eq!(speed_text(Lang::Fr, 2 * 1024 * 1024), "2.0 Mo/s");
        assert_eq!(speed_text(Lang::Fr, 512 * 1024), "512 Ko/s");

        let mut with_vol = TargetCheck::pending(
            TargetId::Relay,
            Some("r1".into()),
            "r1.relay.scnative.dev".into(),
        );
        assert_eq!(volume_tone(&with_vol), Tone::Pending);
        with_vol.cells = [Tone::Ok; 4];
        with_vol.volume = Some(VolumeProbe {
            host: "storage.r1.relay.scnative.dev".into(),
            shape: "clear".into(),
            bytes: 64 * 1024,
            ms: 200,
            cut: false,
            speed: 320 * 1024,
        });
        assert_eq!(volume_tone(&with_vol), Tone::Ok);
        for lang in Lang::ALL {
            assert!(!volume_title(lang, &with_vol).is_empty());
        }
        with_vol.volume.as_mut().unwrap().cut = true;
        assert_eq!(volume_tone(&with_vol), Tone::Fail);
        assert_eq!(volume_title(Lang::En, &with_vol), "VOL: cut off at 64 KB");

        let mut cert_target = target.clone();
        cert_target.probe.as_mut().unwrap().fail = Some(Fail {
            kind: FailKind::TlsCert,
            phase: Some(Phase::Tls),
            after_ms: None,
            detail: None,
        });
        cert_target.probe.as_mut().unwrap().cert_issuer = Some("CN=Proxy".into());
        assert_eq!(
            cell_title(Lang::En, Column::Tls, &cert_target),
            "TLS: foreign certificate: CN=Proxy"
        );
    }
}
