use sc_i18n::Lang;
use sc_net::fail::{Fail, FailKind};

use super::{log_lines, text, text_in};
use crate::fixture::{sample, troubled};
use crate::model::{
    AppProbe, DohProbe, EnvInfo, RelayRoute, ServiceInfo, ServiceRoute, ServiceState, Upstream,
    UpstreamState, Verdict, VolumeProbe,
};

#[test]
fn a_full_report_stays_short_and_names_the_failure() {
    let report = troubled();
    let text = text(&report);
    assert!(text.len() <= 8 * 1024, "{}", text.len());
    assert!(text.starts_with("SoundCloud Desktop network check\n"));
    assert!(text.contains("verdict: reset"));
    assert!(text.contains("hint: zapret-timestamps"));
    assert!(text.contains("tls reset@12ms"), "{text}");
    assert!(text.contains("service zapret"));
    assert!(text.contains("recent:"));
    assert!(!text.to_lowercase().contains("session"), "{text}");
}

#[test]
fn a_relay_line_says_what_goes_through_it_and_what_it_sees() {
    let mut report = troubled();
    let relay = report
        .targets
        .iter_mut()
        .find(|target| target.node.as_deref() == Some("r2"))
        .unwrap();
    let probe = |ok: bool| AppProbe {
        ok,
        status: ok.then_some(200),
        ms: Some(if ok { 120 } else { 10_000 }),
        fail: (!ok).then(|| Fail {
            after_ms: Some(10_000),
            ..Fail::of(FailKind::Timeout)
        }),
    };
    relay.route = Some(RelayRoute {
        services: vec![
            ServiceRoute {
                service: "api".to_string(),
                state: UpstreamState::Backup,
                probe: probe(true),
            },
            ServiceRoute {
                service: "s3".to_string(),
                state: UpstreamState::Down,
                probe: probe(false),
            },
        ],
        upstreams: vec![
            Upstream {
                origin: "main".to_string(),
                state: UpstreamState::Backup,
            },
            Upstream {
                origin: "s3".to_string(),
                state: UpstreamState::Down,
            },
        ],
    });
    let text = text(&report);
    assert!(
        text.contains("via api:200/120ms-backup,s3:timeout@10000ms"),
        "{text}"
    );
    assert!(text.contains("sees main:backup,s3:down"), "{text}");
}

#[test]
fn many_events_are_trimmed_to_fit() {
    let mut report = troubled();
    let event = report.recent[0].clone();
    report.recent = (0..400).map(|_| event.clone()).collect();
    let text = text(&report);
    assert!(text.len() <= 8 * 1024);
    assert!(text.contains("recent:"));
}

#[test]
fn the_log_gets_a_header_a_line_per_target_and_a_summary() {
    let report = troubled();
    let lines = log_lines(&report);
    assert_eq!(lines.len(), report.targets.len() + 3 + 4);
    assert!(lines[0].starts_with(
        "[NetCheck] verdict=reset hint=zapret-timestamps trigger=auto reason=edge-pin"
    ));
    assert!(lines[0].contains(" call=active "), "{}", lines[0]);
    assert!(
        lines[1].starts_with("[NetCheck] env: winws"),
        "{}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("[NetCheck] dns servers: 192.168.1.1"),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].starts_with("[NetCheck] relay r1 r1.relay.scnative.dev FAIL "),
        "{}",
        lines[3]
    );
    assert!(lines[3].contains("tls=reset@12ms"), "{}", lines[3]);
    assert!(lines[3].contains("ts=off"));
    assert!(
        lines[3].ends_with("why=\"tls reset after 12 ms, looks like DPI\""),
        "{}",
        lines[3]
    );
    let tail = &lines[lines.len() - 4..];
    assert_eq!(tail[0], "[NetCheck] works: none");
    assert!(
        tail[1].starts_with("[NetCheck] fails: relay r1: tls reset"),
        "{}",
        tail[1]
    );
    assert!(
        tail[2].starts_with("[NetCheck] reachable: api NONE"),
        "{}",
        tail[2]
    );
    assert!(
        tail[3].starts_with("[NetCheck] app: relays r1,r2 (r1 first)"),
        "{}",
        tail[3]
    );
    let quiet = log_lines(&sample(1));
    assert!(
        quiet[0].contains("dpi=- ts=- proxy=no vpn=- call=-"),
        "{}",
        quiet[0]
    );
}

#[test]
fn a_volume_cut_is_named_in_the_text_and_the_log() {
    let mut report = sample(1);
    report.verdict = Verdict::Cut;
    report.volume = Some(VolumeProbe {
        host: "storage.r1.relay.scnative.dev".to_string(),
        shape: "blackhole".to_string(),
        bytes: 12_000,
        ms: 6_200,
        cut: true,
        speed: 0,
    });
    let line = "first relay download: cut at storage.r1.relay.scnative.dev · blackhole after 11 KB · 6200 ms · 0 KB/s";
    let text = text(&report);
    assert!(text.contains("verdict: cut"), "{text}");
    assert!(text.contains(line), "{text}");
    let lines = log_lines(&report);
    assert!(lines.contains(&format!("[NetCheck] {line}")), "{lines:?}");
}

#[test]
fn a_missing_probe_is_named_in_the_report_and_doh_stays_visible() {
    let mut report = sample(1);
    report.probe_missing = true;
    report.doh = vec![DohProbe {
        provider: "cloudflare".to_string(),
        ok: true,
        ms: Some(35),
        fail: None,
    }];
    let en = text_in(&report, Lang::En);
    assert!(en.contains("env: os probe missing"), "{en}");
    assert!(en.contains("doh: cloudflare ok 35ms"), "{en}");
    let ru = text_in(&report, Lang::Ru);
    assert!(ru.contains("Проверка сети SoundCloud Desktop"), "{ru}");
    assert!(ru.contains("проверка ОС недоступна"), "{ru}");
    let logs = log_lines(&report);
    assert!(logs.iter().any(|line| line.contains("os probe missing")));
}

#[test]
fn report_text_localizes_in_all_seven_languages() {
    let report = troubled();
    for lang in Lang::ALL {
        let rendered = text_in(&report, lang);
        assert!(
            rendered.starts_with(&sc_i18n::text(lang, "netcheck.report_title")),
            "{lang}: {rendered}"
        );
        assert!(rendered.len() <= 8 * 1024);
    }
}

#[test]
fn service_line_renders_live_state_next_to_start_type() {
    let mut report = sample(1_700_000_000_000);
    report.env = Some(EnvInfo {
        services: vec![
            ServiceInfo {
                name: "WinDivert".to_string(),
                start: Some(4),
                state: Some(ServiceState::Running),
                ..ServiceInfo::default()
            },
            ServiceInfo {
                name: "zapret".to_string(),
                start: Some(2),
                state: Some(ServiceState::Stopped),
                ..ServiceInfo::default()
            },
        ],
        ..EnvInfo::default()
    });
    let rendered = text(&report);
    assert!(
        rendered.contains("service WinDivert start=4 state=running"),
        "{rendered}"
    );
    assert!(
        rendered.contains("service zapret start=2 state=stopped"),
        "{rendered}"
    );
}
