use crate::common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_api::testing::Reply;
use sc_diag::diag::{Bundle, EventsBody};
use serde_json::{Value, json};

use common::{RigOptions, build_rig, wait_until};
use sc_diag_app::{DiagInfo, DiagReportResult, INFO_KEY, QUEUE_FILE};

#[tokio::test]
async fn send_report_online_validates_bundle_returns_code_and_opens_debug() {
    let rig = build_rig(
        |hit| match hit.path.as_str() {
            "/diag/bundles" => {
                let bundle: Bundle = serde_json::from_str(&hit.body).unwrap();
                assert_eq!(bundle.check(), Ok(()));
                Reply::json(
                    201,
                    r#"{"code":"SCD-ABCD1234","expires":"2026-12-31T00:00:00Z"}"#,
                )
            }
            _ => Reply::json(200, "{}"),
        },
        RigOptions::default(),
    )
    .await;

    assert!(!rig.net.trace_state().debug_active());
    let out: Value = rig
        .app
        .dispatch("diag.send_report", json!({ "trigger": "manual" }))
        .await
        .unwrap();
    let result: DiagReportResult = serde_json::from_value(out).unwrap();
    assert_eq!(
        result,
        DiagReportResult::Code {
            code: "SCD-ABCD1234".into()
        }
    );
    assert!(rig.net.trace_state().debug_active());
    assert_eq!(rig.server.count("/diag/bundles"), 1);

    let slice = rig.app.store().get(INFO_KEY).unwrap();
    let info: DiagInfo = serde_json::from_value((*slice.value).clone()).unwrap();
    assert_eq!(info.log_dir, rig.log_dir.to_string_lossy());
    assert!(info.log_file.ends_with("desktop.log"));
    assert_eq!(info.last_saved_file, None);

    let ts = rig.app.typescript();
    assert!(ts.contains("\"diag.log\""));
    assert!(ts.contains("\"diag.report_error\""));
    assert!(ts.contains("\"diag.send_report\""));
    assert!(ts.contains("\"diag.info\": DiagInfo;"));
}

#[tokio::test]
async fn send_report_offline_writes_unique_valid_files_and_updates_slice() {
    let rig = build_rig(
        |_| Reply::json(500, r#"{"error":"down"}"#),
        RigOptions::default(),
    )
    .await;

    let first: DiagReportResult = serde_json::from_value(
        rig.app
            .dispatch("diag.send_report", json!({ "trigger": "manual" }))
            .await
            .unwrap(),
    )
    .unwrap();
    let second: DiagReportResult = serde_json::from_value(
        rig.app
            .dispatch("diag.send_report", json!({ "trigger": "netcheck" }))
            .await
            .unwrap(),
    )
    .unwrap();

    let (DiagReportResult::File { file: f1 }, DiagReportResult::File { file: f2 }) =
        (first, second)
    else {
        panic!("expected offline file results");
    };
    assert_ne!(f1, f2);
    for path in [&f1, &f2] {
        let bytes = std::fs::read(path).unwrap();
        let bundle: Bundle = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bundle.check(), Ok(()));
    }

    let slice = rig.app.store().get(INFO_KEY).unwrap();
    let info: DiagInfo = serde_json::from_value((*slice.value).clone()).unwrap();
    assert_eq!(info.last_saved_file.as_deref(), Some(f2.as_str()));
    assert_eq!(
        rig.diag
            .last_saved_file()
            .map(|path| path.to_string_lossy().into_owned()),
        Some(f2)
    );
}

#[tokio::test]
async fn queue_auto_flushes_at_ten_and_on_timer() {
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let rig = build_rig(
        move |hit| match hit.path.as_str() {
            "/diag/events" => {
                let body: EventsBody = serde_json::from_str(&hit.body).unwrap();
                assert_eq!(body.check(), Ok(()));
                count.fetch_add(body.events.len(), Ordering::SeqCst);
                Reply::json(202, "")
            }
            _ => Reply::json(200, "{}"),
        },
        RigOptions {
            flush_interval: Duration::from_millis(200),
            ..RigOptions::default()
        },
    )
    .await;

    for number in 0..10 {
        let _: Value = rig
            .app
            .dispatch(
                "diag.report_error",
                json!({
                    "kind": "unhandled",
                    "message": format!("batch_err_{}", "a".repeat(number + 1)),
                    "stack": null,
                    "componentStack": null,
                    "trace": null,
                    "context": BTreeMap::<String, String>::new(),
                }),
            )
            .await
            .unwrap();
    }

    wait_until(|| seen.load(Ordering::SeqCst) == 10 && rig.diag.queue_len() == 0).await;
    assert_eq!(rig.server.count("/diag/events"), 1);

    let _: Value = rig
        .app
        .dispatch(
            "diag.report_error",
            json!({
                "kind": "rejection",
                "message": "timer_only_error",
                "stack": null,
                "componentStack": null,
                "trace": null,
                "context": {},
            }),
        )
        .await
        .unwrap();

    wait_until(|| seen.load(Ordering::SeqCst) == 11 && rig.diag.queue_len() == 0).await;
    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(rig.data_dir.join(QUEUE_FILE)).unwrap()).unwrap();
    assert_eq!(on_disk["items"].as_array().unwrap().len(), 0);
    assert_eq!(on_disk["in_flight"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn rate_limit_429_and_408_requeue_while_400_drops() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = attempts.clone();
    let rig = build_rig(
        move |hit| match hit.path.as_str() {
            "/diag/events" => {
                let body: EventsBody = serde_json::from_str(&hit.body).unwrap();
                assert_eq!(body.check(), Ok(()));
                match seen.fetch_add(1, Ordering::SeqCst) {
                    0 => Reply::json(429, r#"{"error":"rate_limited"}"#),
                    1 => Reply::json(408, r#"{"error":"timeout"}"#),
                    2 => Reply::json(202, ""),
                    _ => Reply::json(400, r#"{"error":"bad_payload"}"#),
                }
            }
            _ => Reply::json(200, "{}"),
        },
        RigOptions {
            flush_interval: Duration::from_millis(120),
            ..RigOptions::default()
        },
    )
    .await;

    let _: Value = rig
        .app
        .dispatch(
            "diag.report_error",
            json!({
                "kind": "unhandled",
                "message": "requeue_me",
                "stack": null,
                "componentStack": null,
                "trace": null,
                "context": {},
            }),
        )
        .await
        .unwrap();

    wait_until(|| attempts.load(Ordering::SeqCst) >= 3 && rig.diag.queue_len() == 0).await;
    assert_eq!(rig.server.count("/diag/events"), 3);

    let _: Value = rig
        .app
        .dispatch(
            "diag.report_error",
            json!({
                "kind": "unhandled",
                "message": "drop_me_400",
                "stack": null,
                "componentStack": null,
                "trace": null,
                "context": {},
            }),
        )
        .await
        .unwrap();

    wait_until(|| attempts.load(Ordering::SeqCst) >= 4 && rig.diag.queue_len() == 0).await;
    assert_eq!(rig.server.count("/diag/events"), 4);
}

#[tokio::test]
async fn send_report_includes_attached_audio_snapshot_and_trace() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let captured = seen.clone();
    let rig = build_rig(
        move |hit| match hit.path.as_str() {
            "/diag/bundles" => {
                let bundle: Bundle = serde_json::from_str(&hit.body).unwrap();
                assert_eq!(bundle.check(), Ok(()));
                *captured.lock().unwrap() = bundle.log_tail;
                Reply::json(
                    201,
                    r#"{"code":"SCD-AUDIO123","expires":"2026-12-31T00:00:00Z"}"#,
                )
            }
            _ => Reply::json(200, "{}"),
        },
        RigOptions::default(),
    )
    .await;

    let stats = Arc::new(sc_audio_diag::AudioStats::new());
    stats.set_source_format(sc_audio_diag::CodecKind::Mp3, 44_100, 2);
    stats.set_output_format(48_000, 2, 21_333);
    stats.record_callback(512, 240, 0.25, 0.25, 0.0, 0);
    let trace = Arc::new(sc_audio_diag::AudioTraceRing::new(16));
    trace.push(sc_audio_diag::TraceKind::LoadStart, 1, 0);
    trace.push(sc_audio_diag::TraceKind::LoadDone, 1, 42);

    rig.diag.attach_audio(stats, trace);
    assert_eq!(
        rig.diag.audio_snapshot().unwrap().codec,
        sc_audio_diag::CodecKind::Mp3
    );
    assert_eq!(rig.diag.audio_trace().len(), 2);

    let out: Value = rig
        .app
        .dispatch("diag.send_report", json!({ "trigger": "manual" }))
        .await
        .unwrap();
    let result: DiagReportResult = serde_json::from_value(out).unwrap();
    assert_eq!(
        result,
        DiagReportResult::Code {
            code: "SCD-AUDIO123".into()
        }
    );

    let lines = seen.lock().unwrap();
    assert!(lines.iter().any(|l| l.starts_with("[AUDIO] codec=mp3")));
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("[AUDIO_TRACE]") && l.contains("load_done(1,42)"))
    );
}
