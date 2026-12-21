use crate::common;

use sc_api::Call;
use sc_api::testing::Reply;
use sc_diag::diag::ErrorKind;
use sc_model::Track;
use sc_net::trace::valid_trace;
use serde_json::{Value, json};

use common::{RigOptions, build_rig, wait_until};
use sc_diag_app::QUEUE_FILE;

#[tokio::test]
async fn panic_ingestion_and_settings_toggle_respect_send_error_reports() {
    let opted_out = build_rig(
        |_| Reply::json(200, "{}"),
        RigOptions {
            send_error_reports: false,
            seed_panic: Some(("thread 'main' panicked: boom".into(), "frame 0".into())),
            ..RigOptions::default()
        },
    )
    .await;

    assert!(
        opted_out
            .diag
            .errors_snapshot()
            .iter()
            .any(|entry| entry.kind == ErrorKind::Panic)
    );
    assert_eq!(opted_out.diag.queue_len(), 0);
    drop(opted_out);

    let opted_in = build_rig(
        |_| Reply::json(200, "{}"),
        RigOptions {
            send_error_reports: true,
            seed_panic: Some(("thread 'main' panicked: crash".into(), "frame 1".into())),
            ..RigOptions::default()
        },
    )
    .await;

    assert!(
        opted_in
            .diag
            .errors_snapshot()
            .iter()
            .any(|entry| entry.kind == ErrorKind::Panic)
    );
    assert_eq!(opted_in.diag.queue_len(), 1);

    let _: Value = opted_in
        .app
        .dispatch("settings.patch", json!({ "send_error_reports": false }))
        .await
        .unwrap();

    wait_until(|| opted_in.diag.queue_len() == 0).await;
    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(opted_in.data_dir.join(QUEUE_FILE)).unwrap())
            .unwrap();
    assert_eq!(on_disk["items"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn api_500_captures_request_error_while_diag_500_does_not() {
    let rig = build_rig(
        |hit| match hit.path.as_str() {
            path if path.starts_with("/tracks/1") => Reply::json(500, r#"{"error":"boom"}"#),
            "/diag/events" => Reply::json(500, r#"{"error":"diag_down"}"#),
            _ => Reply::json(200, "{}"),
        },
        RigOptions::default(),
    )
    .await;

    let _ = rig
        .api
        .call::<Value>(Call::post("/diag/events").json(&json!({})).quiet())
        .await;
    let _ = rig
        .api
        .call::<Value>(Call::get("/tracks/1?session_id=secret123").quiet())
        .await;

    wait_until(|| {
        rig.diag
            .errors_snapshot()
            .iter()
            .any(|entry| entry.kind == ErrorKind::Request)
    })
    .await;

    let requests: Vec<_> = rig
        .diag
        .errors_snapshot()
        .into_iter()
        .filter(|entry| entry.kind == ErrorKind::Request)
        .collect();
    assert_eq!(requests.len(), 1);
    let entry = &requests[0];
    assert_eq!(
        entry.context.get("service").map(String::as_str),
        Some("api")
    );
    assert_eq!(
        entry.context.get("path").map(String::as_str),
        Some("/tracks/1")
    );
    assert_eq!(
        entry.context.get("class").map(String::as_str),
        Some("ApiError")
    );
    assert!(entry.trace.as_deref().is_some_and(valid_trace));
    assert!(rig.net.trace_state().debug_active());
}

#[tokio::test]
async fn cache_resolve_failure_captures_stream_request_error() {
    let rig = build_rig(
        |hit| match hit.path.as_str() {
            path if path.starts_with("/resolve") => Reply::json(502, r#"{"error":"upstream"}"#),
            _ => Reply::json(200, "{}"),
        },
        RigOptions::default(),
    )
    .await;

    assert!(
        rig.cache
            .resolve_track("https://soundcloud.com/artist/track")
            .await
            .is_none()
    );

    wait_until(|| {
        rig.diag
            .errors_snapshot()
            .iter()
            .any(|entry| entry.kind == ErrorKind::Request)
    })
    .await;

    let entry = rig
        .diag
        .errors_snapshot()
        .into_iter()
        .find(|entry| entry.kind == ErrorKind::Request)
        .unwrap();
    assert_eq!(
        entry.context.get("service").map(String::as_str),
        Some("stream")
    );
    assert_eq!(
        entry.context.get("path").map(String::as_str),
        Some("/resolve")
    );
    assert!(entry.trace.as_deref().is_some_and(valid_trace));
    assert!(rig.net.trace_state().debug_active());
}

#[tokio::test]
async fn player_load_error_captures_playback_and_rpc_log_sanitizes() {
    let rig = build_rig(
        |_| Reply::json(500, r#"{"error":"broken_stream"}"#),
        RigOptions::default(),
    )
    .await;

    let _: Value = rig
        .app
        .dispatch(
            "diag.log",
            json!({
                "level": "warn",
                "message": "line1\nline2 Bearer supersecret999 #t=abcdef01",
            }),
        )
        .await
        .unwrap();
    let log_text = std::fs::read_to_string(rig.diag.log_sink().path()).unwrap();
    assert!(log_text.contains("[WARN] line1 line2 Bearer *** #t=***"));
    assert!(!log_text.contains("supersecret999"));
    assert!(!log_text.contains("abcdef01"));

    assert!(
        rig.app
            .dispatch(
                "diag.log",
                json!({ "level": "FAKE]\n[ERROR", "message": "x" })
            )
            .await
            .is_err()
    );

    let _: Value = rig
        .app
        .dispatch(
            "diag.report_error",
            json!({
                "kind": "unhandled",
                "message": "ResizeObserver loop limit exceeded",
                "stack": null,
                "component_stack": null,
                "trace": null,
                "context": {},
            }),
        )
        .await
        .unwrap();
    assert!(rig.diag.errors_snapshot().is_empty());
    assert!(!rig.net.trace_state().debug_active());

    let track: Track = serde_json::from_value(json!({
        "id": 999,
        "urn": "soundcloud:tracks:999",
        "title": "Broken Track",
        "duration": 180000,
        "user": {
            "id": 1,
            "urn": "soundcloud:users:1",
            "username": "artist"
        }
    }))
    .unwrap();
    rig.player.play(track, None, None);

    wait_until(|| {
        rig.diag
            .errors_snapshot()
            .iter()
            .any(|entry| entry.kind == ErrorKind::Playback)
    })
    .await;

    let playback = rig
        .diag
        .errors_snapshot()
        .into_iter()
        .find(|entry| entry.kind == ErrorKind::Playback)
        .unwrap();
    assert_eq!(
        playback.context.get("urn").map(String::as_str),
        Some("soundcloud:tracks:999")
    );
    assert_eq!(
        playback.context.get("quality").map(String::as_str),
        Some("hq")
    );
    assert!(
        playback
            .context
            .get("reason")
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 80)
    );
    assert!(rig.net.trace_state().debug_active());
}
