use std::collections::BTreeMap;

use sc_diag::diag::{
    App, Bundle, ErrorEntry, ErrorKind, EventsBody, MAX_BUNDLE_BYTES, MAX_LOG_LINES, Service,
    Session, TriggerKind,
};
use sc_net::attempt::hop_label;
use sc_net::{Attempt, Role, Tier};
use serde_json::Value;
use tempfile::TempDir;

use sc_diag_app::audio;
use sc_diag_app::bundle::{Inputs, LOG_READ_BYTES, build, build_with_audio, log_tail};
use sc_diag_app::errors::{ErrorInput, entry_of};

fn sample_inputs() -> Inputs {
    Inputs {
        app: App {
            version: "8.7.0".into(),
            os: "macos".into(),
            os_version: "15.0".into(),
            arch: "aarch64".into(),
            install: "dmg".into(),
            locale: "ru".into(),
            id: "a1b2c3d4e5f6".into(),
        },
        session: Session {
            uptime_s: 5,
            logged_in: true,
            premium: false,
            quality: "hq".into(),
            route: BTreeMap::from([
                ("main".to_string(), "relay:r2".to_string()),
                ("star".to_string(), "direct".to_string()),
            ]),
        },
        trigger: TriggerKind::Render,
        netcheck: Some("net text".into()),
        log_path: None,
    }
}

fn sample_attempt(error_len: usize) -> Attempt {
    Attempt {
        at_ms: 1_700_000_000_000,
        trace: format!("{}{}", "1".repeat(16), "2".repeat(16)),
        span: "3".repeat(16),
        debug: true,
        service: Service::Stream,
        method: "GET".into(),
        path: "/stream/soundcloud:tracks:123?quality=hq&session_id=secret99".into(),
        hop: "r2".into(),
        origin: "stream.scnative.dev".into(),
        tier: Tier::Relay,
        role: Role::Primary,
        source: "api",
        status: 0,
        ms: 10012,
        error: Some("x".repeat(error_len)),
        fail: None,
        bytes: 0,
    }
}

fn sample_render_error(tag: usize) -> ErrorEntry {
    entry_of(ErrorInput {
        kind: ErrorKind::Render,
        message: format!("bad Bearer abcdefghijk {tag}"),
        stack: Some("Error: boom\n    at a (http://x/assets/index-Ab12.js:1:2)".into()),
        component_stack: Some("c".repeat(5000)),
        trace: None,
        context: BTreeMap::from([("route".to_string(), "/library".to_string())]),
    })
}

fn parsed(bytes: &[u8]) -> Bundle {
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn bundle_shape_redaction_and_contract_check() {
    let bytes = build(
        sample_inputs(),
        vec![sample_attempt(10)],
        vec![sample_render_error(1)],
    );
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("secret99"));
    assert!(text.contains("session_id=***"));
    assert!(!text.contains("abcdefghijk"));
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["kind"], "scd-diagnostics");
    assert_eq!(json["v"], 1);
    assert_eq!(json["trigger"]["kind"], "render");
    assert_eq!(json["trigger"]["error"], 0);
    assert_eq!(parsed(&bytes).check(), Ok(()));

    let body = EventsBody {
        app: sample_inputs().app,
        events: vec![sample_render_error(2)],
    };
    assert_eq!(body.check(), Ok(()));
}

#[test]
fn log_tail_handles_cyrillic_across_one_mib_seek_boundary() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("desktop.log");
    let mut lines = Vec::new();
    let mut total = 0usize;
    let mut index = 0usize;
    while total < (LOG_READ_BYTES as usize) + 64 * 1024 {
        let line = format!(
            "[2026-12-02 10:00:00] [WARN] кириллица_{index:06} {}",
            "ж".repeat(37)
        );
        total += line.len() + 1;
        lines.push(line);
        index += 1;
    }
    lines.push("[2026-12-02 10:00:01] [ERROR] финальная ошибка ?token=secret77".into());
    std::fs::write(&path, lines.join("\n")).unwrap();

    let tail = log_tail(&path);
    assert_eq!(tail.len(), MAX_LOG_LINES);
    assert!(tail.iter().all(|line| !line.contains('\u{FFFD}')));
    assert!(tail.iter().all(|line| line.starts_with("[2026-12-02 ")));
    assert!(tail.last().unwrap().contains("финальная ошибка"));
    assert!(tail.iter().all(|line| !line.contains("secret77")));
}

#[test]
fn worst_case_bundle_trims_under_cap_and_preserves_trigger_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("desktop.log");
    let log_lines: Vec<String> = (0..4000)
        .map(|index| {
            format!(
                "[2026-12-02 10:00:00] [WARN] кириллица {index} {}",
                "ю".repeat(160)
            )
        })
        .collect();
    std::fs::write(&path, log_lines.join("\n")).unwrap();

    let mut inputs = sample_inputs();
    inputs.log_path = Some(path);
    inputs.netcheck = Some("n".repeat(20_000));

    let attempts: Vec<Attempt> = (0..300)
        .map(|index| {
            let mut item = sample_attempt(1000);
            item.status = index;
            item
        })
        .collect();

    let mut errors: Vec<ErrorEntry> = (0..50)
        .map(|index| {
            let mut ctx = BTreeMap::new();
            for key in 0..10 {
                ctx.insert(format!("k{key:02}"), "v".repeat(300));
            }
            entry_of(ErrorInput {
                kind: if index == 49 {
                    ErrorKind::Render
                } else {
                    ErrorKind::Unhandled
                },
                message: format!("error_{index:02}_{}", "m".repeat(1900)),
                stack: Some(format!("Error: e{index}\n{}", "s".repeat(7900))),
                component_stack: Some("c".repeat(4000)),
                trace: Some("ab".repeat(16)),
                context: ctx,
            })
        })
        .collect();
    let trigger_fingerprint = errors[49].fingerprint.clone();
    let trigger_message = errors[49].message.clone();
    errors.iter_mut().for_each(|entry| entry.count = 1);

    let bytes = build(inputs, attempts, errors);
    assert!(bytes.len() <= MAX_BUNDLE_BYTES);
    let bundle = parsed(&bytes);
    assert_eq!(bundle.check(), Ok(()));
    assert!(bundle.errors.len() < 50);
    let idx = bundle.trigger.error.expect("trigger error kept") as usize;
    assert_eq!(bundle.errors[idx].fingerprint, trigger_fingerprint);
    assert_eq!(bundle.errors[idx].message, trigger_message);
}

#[test]
fn every_hop_label_passes_contract_check() {
    let hosts = [
        ("api.scnative.dev", Tier::Direct),
        ("stream.r2.relay.scnative.dev", Tier::Relay),
        ("r2.relay.scnative.dev", Tier::Relay),
        ("stream.relay.scnative.dev", Tier::Relay),
        ("p1.pro.scnative.dev", Tier::Pro),
        ("pro.scnative.dev", Tier::Pro),
    ];
    for (host, tier) in hosts {
        let mut each = sample_attempt(1);
        each.hop = hop_label(host, tier);
        let bytes = build(sample_inputs(), vec![each], Vec::new());
        assert_eq!(parsed(&bytes).check(), Ok(()), "{host}");
    }
}

#[test]
fn audio_summary_and_trace_fit_contract_even_when_log_tail_is_full() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("desktop.log");
    let log_lines: Vec<String> = (0..200)
        .map(|i| format!("[2026-12-02 10:00:00] [WARN] line_{i}"))
        .collect();
    std::fs::write(&path, log_lines.join("\n")).unwrap();

    let stats = sc_audio_diag::AudioStats::new();
    stats.set_source_format(sc_audio_diag::CodecKind::Aac, 44_100, 2);
    stats.set_output_format(48_000, 2, 21_333);
    stats.set_stages(
        sc_audio_diag::StageMask(sc_audio_diag::StageMask::EQ | sc_audio_diag::StageMask::LIMITER),
        false,
    );
    stats.record_callback(1024, 310, 0.5, 0.25, -1.0, 0);
    stats.set_ttfa_ms(85);

    let ring = sc_audio_diag::AudioTraceRing::new(16);
    ring.push(sc_audio_diag::TraceKind::LoadStart, 0, 0);
    ring.push(sc_audio_diag::TraceKind::FormatDetected, 44_100, 2);
    ring.push(sc_audio_diag::TraceKind::SeekDone, 12_000, 14);

    let audio_lines = audio::format_lines(Some(&stats.snapshot()), &ring.dump());
    assert!(
        audio_lines
            .iter()
            .any(|l| l.starts_with("[AUDIO] codec=aac"))
    );
    assert!(audio_lines.iter().any(|l| l.starts_with("[AUDIO_TRACE]")));

    let mut inputs = sample_inputs();
    inputs.log_path = Some(path);
    let bytes = build_with_audio(inputs, Vec::new(), Vec::new(), audio_lines);
    let bundle = parsed(&bytes);
    assert_eq!(bundle.check(), Ok(()));
    assert_eq!(bundle.log_tail.len(), MAX_LOG_LINES);
    assert!(
        bundle
            .log_tail
            .iter()
            .any(|l| l.contains("[AUDIO] codec=aac") && l.contains("stages=eq,limiter"))
    );
    assert!(
        bundle
            .log_tail
            .iter()
            .any(|l| l.contains("[AUDIO_TRACE]") && l.contains("seek_done(12000,14)"))
    );
}
