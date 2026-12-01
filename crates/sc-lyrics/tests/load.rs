mod common;

use common::*;
use std::time::Duration;

use sc_api::testing::Gate;
use sc_lyrics::Timing;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn synced_lyrics_load_with_the_source_and_the_lines() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    let entry = rig.entry(1);
    assert_eq!(entry["source"], "lrclib");
    assert_eq!(entry["language"], "en");
    assert_eq!(entry["own"], false);
    let lines = entry["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0]["pause"], true);
    assert_eq!(lines[1]["text"], "first");
    assert_eq!(lines[1]["time"], 10.0);
    assert_eq!(rig.server.count(&lyrics_path(1)), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_status_runs_from_loading_to_the_answer_and_a_404_is_none() {
    let gate = Gate::closed();
    let script = Script::default()
        .on(&lyrics_path(1), [plain("la la").until(&gate)])
        .on(&lyrics_path(2), [status(404)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "loading").await;
    gate.open();
    rig.status_is(1, "plain").await;
    assert_eq!(rig.entry(1)["plain"], "la la");
    rig.call("lyrics.open", json!({ "urn": urn(2) })).await;
    rig.status_is(2, "none").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_error_is_retried_once_then_shown_and_a_retry_call_recovers() {
    let script = Script::default().on(&lyrics_path(1), [status(500), status(500), found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "error").await;
    assert_eq!(rig.server.count(&lyrics_path(1)), 2);
    rig.call("lyrics.retry", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pending_lyrics_show_polling_until_the_next_poll() {
    let script = Script::default().on(&lyrics_path(1), [pending(), found(SONG)]);
    let slow = Timing {
        poll_fast: Duration::from_secs(3600),
        poll_slow: Duration::from_secs(3600),
        ..timing()
    };
    let dir = tempfile::tempdir().unwrap();
    let rig = open(dir.path(), script, slow).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.until("polling shows", || {
        let entry = rig.entry(1);
        entry["status"] == "loading" && entry["polling"] == true
    })
    .await;
    assert_eq!(rig.server.count(&lyrics_path(1)), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pending_lyrics_are_polled_until_they_arrive() {
    let script = Script::default().on(&lyrics_path(1), [pending(), pending(), found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    assert_eq!(rig.entry(1)["polling"], false);
    assert_eq!(rig.server.count(&lyrics_path(1)), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pending_lyrics_nobody_watches_are_not_polled_and_wait_for_a_retry() {
    let gate = Gate::closed();
    let script = Script::default().on(&lyrics_path(1), [pending().until(&gate), found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "loading").await;
    rig.call("lyrics.close", json!({ "urn": urn(1) })).await;
    gate.open();
    rig.status_is(1, "pending").await;
    assert_eq!(rig.entry(1)["polling"], false);
    assert_eq!(rig.server.count(&lyrics_path(1)), 1);
    rig.call("lyrics.retry", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_tracks_never_reach_the_server() {
    let (rig, _dir) = rig(Script::default()).await;
    rig.call("lyrics.open", json!({ "urn": "local:tracks:abc" }))
        .await;
    rig.call("lyrics.retry", json!({ "urn": "local:tracks:abc" }))
        .await;
    assert!(rig.get("lyrics:local:tracks:abc").is_none());
    assert!(
        rig.server
            .hits()
            .iter()
            .all(|hit| !hit.path.starts_with("/lyrics"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn word_timed_lyrics_arrive_with_marks() {
    let words = json!({
        "syncedWords": "[00:01.00]<00:01.00>ab <00:02.00>cd<00:04.00>",
        "syncedLrc": "[00:01.00]ab cd",
        "plainText": null,
        "source": "musixmatch",
        "status": "found",
    });
    let script = Script::default().on(&lyrics_path(1), [ok(&words.to_string())]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    let line = &rig.entry(1)["lines"][0];
    assert_eq!(line["words"], true);
    assert_eq!(line["marks"].as_array().unwrap().len(), 3);
    assert_eq!(line["marks"][1]["p"], 0.5);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_cache_stays_bounded_and_keeps_what_is_watched() {
    let (rig, _dir) = rig(Script::default().on("/lyrics", [status(404)])).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "none").await;
    for id in 2..60 {
        rig.call("lyrics.open", json!({ "urn": urn(id) })).await;
        rig.call("lyrics.close", json!({ "urn": urn(id) })).await;
        rig.status_is(id, "none").await;
    }
    let held = rig.keys("lyrics:");
    assert!(held.len() <= 25, "{} entries", held.len());
    assert!(held.contains(&format!("lyrics:{}", urn(1))));
    assert!(held.contains(&format!("lyrics:{}", urn(59))));
}
