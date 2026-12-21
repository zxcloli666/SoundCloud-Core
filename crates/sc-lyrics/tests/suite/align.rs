use crate::common;

use common::*;
use std::time::Duration;

use sc_api::testing::{Gate, Reply};
use sc_lyrics::Timing;
use serde_json::json;

fn align_path(id: i64) -> String {
    format!("{}/align", lyrics_path(id))
}

fn plain_align(status: &str) -> Reply {
    ok(&json!({
        "plainText": "la la",
        "syncedLrc": null,
        "source": "genius",
        "status": "found",
        "alignStatus": status,
    })
    .to_string())
}

fn align_reply(status: &str) -> Reply {
    ok(&json!({ "status": status }).to_string())
}

#[tokio::test]
async fn align_queued_polls_until_synced() {
    let gate = Gate::closed();
    let script = Script::default()
        .on(
            &format!("GET {}", lyrics_path(1)),
            [plain_align("available"), plain_align("queued"), found(SONG)],
        )
        .on(
            &format!("POST {}", align_path(1)),
            [align_reply("queued").until(&gate)],
        );
    let (_dir, rig) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;
    assert_eq!(rig.entry(1)["align_status"], "available");
    assert_eq!(rig.entry(1)["align_requesting"], false);

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    rig.until("alignRequesting is true", || {
        rig.entry(1)["align_requesting"] == true
    })
    .await;
    gate.open();

    rig.status_is(1, "synced").await;
    assert_eq!(rig.entry(1)["align_requesting"], false);
    assert_eq!(rig.server.count(&align_path(1)), 1);
    assert!(rig.server.count(&lyrics_path(1)) >= 3);
}

#[tokio::test]
async fn align_synced_reloads_immediately() {
    let script = Script::default()
        .on(
            &format!("GET {}", lyrics_path(1)),
            [plain_align("available"), found(SONG)],
        )
        .on(&format!("POST {}", align_path(1)), [align_reply("synced")]);
    let (_dir, rig) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    assert_eq!(rig.entry(1)["align_requesting"], false);
    assert_eq!(rig.server.count(&align_path(1)), 1);
    assert_eq!(rig.server.count(&lyrics_path(1)), 2);
}

#[tokio::test]
async fn align_unavailable_updates_status() {
    let script = Script::default()
        .on(
            &format!("GET {}", lyrics_path(1)),
            [plain_align("available")],
        )
        .on(
            &format!("POST {}", align_path(1)),
            [align_reply("unavailable")],
        );
    let (_dir, rig) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    rig.until("alignStatus is unavailable", || {
        rig.entry(1)["align_status"] == "unavailable" && rig.entry(1)["align_requesting"] == false
    })
    .await;
}

#[tokio::test]
async fn align_errors_emit_notices() {
    let script = Script::default()
        .on(
            &format!("GET {}", lyrics_path(1)),
            [plain_align("available")],
        )
        .on(
            &format!("POST {}", align_path(1)),
            [
                Reply::json(403, r#"{"code":"star_required"}"#),
                Reply::json(429, r#"{"code":"rate_limited"}"#).header("Retry-After", "42"),
                status(500),
            ],
        );
    let (_dir, rig) = rig(script).await;
    let mut changes = rig.changes();
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    let n1 = rig.notice(&mut changes).await;
    assert_eq!(n1["kind"], "align_star_required");
    assert_eq!(n1["urn"], urn(1));

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    let n2 = rig.notice(&mut changes).await;
    assert_eq!(n2["kind"], "align_rate_limited");
    assert_eq!(n2["urn"], urn(1));
    assert_eq!(n2["retry_after"], 42);

    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    let n3 = rig.notice(&mut changes).await;
    assert_eq!(n3["kind"], "align_failed");
    assert_eq!(n3["urn"], urn(1));
    assert_eq!(rig.entry(1)["align_requesting"], false);
}

#[tokio::test]
async fn align_ignores_local_and_already_queued() {
    let script = Script::default()
        .on(&format!("GET {}", lyrics_path(1)), [plain_align("queued")])
        .on(&format!("POST {}", align_path(1)), [align_reply("queued")]);
    let slow = Timing {
        align_poll: Duration::from_secs(3600),
        ..timing()
    };
    let dir = tempfile::tempdir().unwrap();
    let rig = open(dir.path(), script, slow).await;
    rig.call("lyrics.align", json!({ "urn": "local:tracks:abc" }))
        .await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;
    rig.call("lyrics.align", json!({ "urn": urn(1) })).await;
    assert_eq!(rig.server.count(&align_path(1)), 0);
}

#[tokio::test]
async fn align_poll_stops_on_close_and_resumes_on_open() {
    let script = Script::default()
        .on(
            &format!("GET {}", lyrics_path(1)),
            [plain_align("queued"), found(SONG)],
        )
        .on(&format!("POST {}", align_path(1)), [align_reply("queued")]);
    let dir = tempfile::tempdir().unwrap();
    let slow = Timing {
        align_poll: Duration::from_millis(25),
        ..timing()
    };
    let rig = open(dir.path(), script, slow).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "plain").await;
    rig.call("lyrics.close", json!({ "urn": urn(1) })).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(rig.server.count(&lyrics_path(1)), 1);

    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
}
