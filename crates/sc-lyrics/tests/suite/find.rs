use crate::common;

use common::*;
use serde_json::{Value, json};

const LRC: &str = "[00:01.00]hello\n[00:05.00]world";

fn candidates(items: Value) -> sc_api::testing::Reply {
    ok(&json!({ "candidates": items }).to_string())
}

fn find(rig: &Rig) -> Value {
    rig.get("lyrics.find").unwrap()
}

fn first_batch() -> Value {
    json!([
        { "lrclibId": 11, "artist": "a", "title": "t", "album": null, "durationSec": 180.0, "syncedLrc": LRC, "plainText": null },
        { "lrclibId": 12, "artist": "b", "title": "u", "album": "x", "durationSec": 240.0, "syncedLrc": null, "plainText": "la\nla" },
        { "lrclibId": 13, "artist": "c", "title": "v", "album": null, "durationSec": 180.0, "syncedLrc": null, "plainText": null },
    ])
}

#[tokio::test]
async fn a_search_lists_usable_picks_caches_and_uses_one_as_own_text() {
    let script = Script::default()
        .on(
            "/lyrics/candidates",
            [candidates(first_batch()), candidates(json!([]))],
        )
        .on(&format!("PUT {}", own_path(1)), [ok(
            &json!({ "syncedLrc": LRC, "source": "lrclib", "status": "found", "own": true, "lrclibId": 11 }).to_string(),
        )]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.play(1);
    rig.call("lyrics.find_open", json!({ "urn": urn(1) })).await;
    rig.until("the picks arrive", || {
        find(&rig)["picks"]
            .as_array()
            .is_some_and(|picks| picks.len() == 2)
    })
    .await;
    let view = find(&rig);
    let query = view["query"].as_str().unwrap().to_owned();
    assert!(query.contains("track 1"));
    assert_eq!(view["picks"][0]["lrclib_id"], 11);
    assert_eq!(view["picks"][0]["synced"], true);
    assert_eq!(view["picks"][0]["same_length"], true);
    assert_eq!(view["picks"][1]["synced"], false);
    assert_eq!(view["picks"][1]["same_length"], false);
    assert_eq!(view["picks"][1]["length"], "4:00");
    rig.call("lyrics.find_type", json!({ "query": "nothing here" }))
        .await;
    rig.until("the empty answer", || find(&rig)["empty"] == true)
        .await;
    assert_eq!(rig.server.count("/lyrics/candidates"), 2);
    rig.call("lyrics.find_type", json!({ "query": query }))
        .await;
    rig.until("the cached picks are back", || {
        find(&rig)["picks"]
            .as_array()
            .is_some_and(|picks| picks.len() == 2)
    })
    .await;
    assert_eq!(rig.server.count("/lyrics/candidates"), 2);
    assert_eq!(
        rig.call("lyrics.find_use", json!({ "lrclib_id": 11 }))
            .await,
        true
    );
    let sends = rig.hits_of("PUT", &own_path(1), 1).await;
    assert!(sends[0].body.contains("\"lrclibId\":11"));
    rig.until("the pick is marked current", || {
        find(&rig)["picks"][0]["current"] == true
    })
    .await;
    assert_eq!(
        rig.call("lyrics.find_use", json!({ "lrclib_id": 11 }))
            .await,
        false
    );
    assert_eq!(
        rig.call("lyrics.find_use", json!({ "lrclib_id": 999 }))
            .await,
        false
    );
    rig.call("lyrics.find_close", json!(null)).await;
    rig.until("closed", || find(&rig)["urn"].is_null()).await;
    assert_eq!(find(&rig)["picks"], json!([]));
}

#[tokio::test]
async fn a_failed_search_says_so_and_retries() {
    let script = Script::default().on(
        "/lyrics/candidates",
        [status(500), candidates(first_batch())],
    );
    let (_dir, rig) = rig(script).await;
    rig.play(1);
    rig.call("lyrics.find_open", json!({ "urn": urn(1) })).await;
    rig.until("failed", || find(&rig)["failed"] == true).await;
    rig.call("lyrics.find_retry", json!(null)).await;
    rig.until("recovered", || {
        find(&rig)["picks"]
            .as_array()
            .is_some_and(|picks| picks.len() == 2)
    })
    .await;
    assert_eq!(find(&rig)["failed"], false);
}

#[tokio::test]
async fn picking_a_word_synced_candidate_saves_both_lrc_and_words() {
    let words = "[00:01.00]<00:01.00>hello<00:02.00>\n[00:05.00]<00:05.00>world<00:06.00>";
    let items = json!([{
        "lrclibId": 21,
        "artist": "a",
        "title": "t",
        "album": null,
        "durationSec": 180.0,
        "syncedLrc": LRC,
        "syncedWords": words,
        "plainText": "hello\nworld",
    }]);
    let script = Script::default()
        .on("/lyrics/candidates", [candidates(items)])
        .on(
            &format!("PUT {}", own_path(1)),
            [ok(&json!({
                "syncedLrc": LRC,
                "syncedWords": words,
                "plainText": "hello\nworld",
                "source": "lrclib",
                "status": "found",
                "own": true,
                "lrclibId": 21,
            })
            .to_string())],
        );
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.play(1);
    rig.call("lyrics.find_open", json!({ "urn": urn(1) })).await;
    rig.until("candidate loaded", || {
        find(&rig)["picks"]
            .as_array()
            .is_some_and(|picks| picks.len() == 1)
    })
    .await;
    assert_eq!(
        rig.call("lyrics.find_use", json!({ "lrclib_id": 21 }))
            .await,
        true
    );
    let sends = rig.hits_of("PUT", &own_path(1), 1).await;
    let body: serde_json::Value = serde_json::from_str(&sends[0].body).unwrap();
    assert_eq!(body["syncedLrc"], LRC);
    assert_eq!(body["syncedWords"], words);
    assert_eq!(body["lrclibId"], 21);
}
