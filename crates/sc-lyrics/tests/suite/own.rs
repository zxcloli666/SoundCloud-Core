use crate::common;

use common::*;
use sc_api::testing::Gate;
use serde_json::json;

const LRC: &str = "[00:01.00]hello\n[00:05.00]world";

#[tokio::test]
async fn a_pasted_text_shows_at_once_survives_a_failure_and_syncs_on_retry() {
    let sent = Gate::closed();
    let script = Script::default().on(&lyrics_path(1), [status(404)]).on(
        &format!("PUT {}", own_path(1)),
        [status(500), saved(LRC).until(&sent)],
    );
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "none").await;
    rig.call("lyrics.paste", json!({ "urn": urn(1), "text": LRC }))
        .await;
    rig.until("the failed send is shown", || {
        let entry = rig.entry(1);
        entry["status"] == "synced" && entry["unsynced"] == true && entry["own"] == true
    })
    .await;
    let sends = rig.hits_of("PUT", &own_path(1), 2).await;
    assert!(sends[0].body.contains("syncedLrc"));
    sent.open();
    rig.until("the save lands", || {
        let entry = rig.entry(1);
        entry["unsynced"] == false && entry["source"] == "user"
    })
    .await;
    assert_eq!(rig.entry(1)["lines"][0]["text"], "hello");
    assert_eq!(rig.edit(1), LRC);
}

#[tokio::test]
async fn a_plain_text_is_saved_as_plain() {
    let script = Script::default().on(
        &format!("PUT {}", own_path(1)),
        [ok(
            &json!({ "plainText": "la la", "source": "user", "status": "found", "own": true })
                .to_string(),
        )],
    );
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.paste", json!({ "urn": urn(1), "text": "la la" }))
        .await;
    let sends = rig.hits_of("PUT", &own_path(1), 1).await;
    assert!(sends[0].body.contains("plainText"));
    rig.until("the plain text lands", || {
        let entry = rig.entry(1);
        entry["status"] == "plain" && entry["own"] == true && entry["unsynced"] == false
    })
    .await;
}

#[tokio::test]
async fn bad_input_and_a_signed_out_user_are_refused() {
    let (_dir, rig) = rig(Script::default()).await;
    assert_eq!(
        rig.fail("lyrics.paste", json!({ "urn": urn(1), "text": LRC }))
            .await,
        "signed_out"
    );
    rig.sign_in().await;
    assert_eq!(
        rig.fail("lyrics.paste", json!({ "urn": urn(1), "text": "  " }))
            .await,
        "unsavable"
    );
    let verdict = rig.call("lyrics.check", json!({ "text": LRC })).await;
    assert_eq!(verdict["can_save"], true);
    assert_eq!(rig.server.count(&own_path(1)), 0);
}

#[tokio::test]
async fn a_refused_save_is_dropped_with_a_notice_and_not_retried() {
    let script = Script::default()
        .on(&lyrics_path(1), [status(404)])
        .on(&format!("PUT {}", own_path(1)), [status(422)]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "none").await;
    let mut changes = rig.changes();
    rig.call("lyrics.paste", json!({ "urn": urn(1), "text": LRC }))
        .await;
    let notice = rig.notice(&mut changes).await;
    assert_eq!(notice, json!({ "kind": "save_refused", "urn": urn(1) }));
    rig.status_is(1, "none").await;
    assert_eq!(rig.server.count(&own_path(1)), 1);
}

#[tokio::test]
async fn a_reset_deletes_the_own_text_and_a_failed_reset_says_so() {
    let script = Script::default()
        .on(&lyrics_path(1), [saved(LRC), found(SONG)])
        .on(&format!("DELETE {}", own_path(1)), [status(500), ok("{}")]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.until("own text", || rig.entry(1)["own"] == true).await;
    let mut changes = rig.changes();
    assert_eq!(
        rig.fail("lyrics.reset", json!({ "urn": urn(1) })).await,
        "failed"
    );
    let notice = rig.notice(&mut changes).await;
    assert_eq!(notice, json!({ "kind": "reset_failed", "urn": urn(1) }));
    rig.call("lyrics.reset", json!({ "urn": urn(1) })).await;
    rig.until("the source text is back", || {
        let entry = rig.entry(1);
        entry["own"] == false && entry["source"] == "lrclib"
    })
    .await;
    assert_eq!(rig.server.count(&own_path(1)), 2);
}

#[tokio::test]
async fn the_old_pending_file_is_sent_after_sign_in_for_its_user_only() {
    let dir = tempfile::tempdir().unwrap();
    let old = |user: &str, id: i64, at: u64| json!({ "user": user, "urn": urn(id), "input": { "plainText": format!("text {id}") }, "at": at });
    write_old(
        dir.path(),
        "sc-own-lyrics.json",
        1,
        json!({ "pending": {
            format!("{ME}|{}", urn(1)): old(ME, 1, 1000),
            "other|x": old("soundcloud:users:99", 2, 2000),
        } }),
    );
    let script = Script::default().on(
        &format!("PUT {}", own_path(1)),
        [ok(
            &json!({ "plainText": "text 1", "source": "user", "status": "found", "own": true })
                .to_string(),
        )],
    );
    let rig = open(dir.path(), script, timing()).await;
    assert_eq!(rig.server.count(&own_path(1)), 0);
    rig.sign_in().await;
    let sends = rig.hits_of("PUT", &own_path(1), 1).await;
    assert!(sends[0].body.contains("text 1"));
    assert_eq!(rig.server.count(&own_path(2)), 0);
}

#[tokio::test]
async fn a_pending_text_survives_a_restart_and_is_sent_by_the_next_run() {
    let dir = tempfile::tempdir().unwrap();
    {
        let script = Script::default().on(&format!("PUT {}", own_path(1)), [status(500)]);
        let rig = open(dir.path(), script, timing()).await;
        rig.sign_in().await;
        rig.call("lyrics.paste", json!({ "urn": urn(1), "text": LRC }))
            .await;
        rig.hits_of("PUT", &own_path(1), 1).await;
        rig.lyrics.flush().await.unwrap();
    }
    let script = Script::default().on(&format!("PUT {}", own_path(1)), [saved(LRC)]);
    let rig = open(dir.path(), script, timing()).await;
    rig.sign_in().await;
    rig.hits_of("PUT", &own_path(1), 1).await;
}

#[tokio::test]
async fn a_delete_that_overtakes_a_send_in_flight_leaves_the_text_deleted() {
    let held = Gate::closed();
    let script = Script::default()
        .on(&lyrics_path(1), [status(404)])
        .on(&format!("PUT {}", own_path(1)), [saved(LRC).until(&held)])
        .on(&format!("DELETE {}", own_path(1)), [ok("{}")]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "none").await;
    rig.call("lyrics.paste", json!({ "urn": urn(1), "text": LRC }))
        .await;
    rig.hits_of("PUT", &own_path(1), 1).await;
    assert_eq!(rig.entry(1)["unsynced"], true);
    let reset = {
        let app = rig.app.clone();
        let args = json!({ "urn": urn(1) });
        tokio::spawn(async move { app.dispatch("lyrics.reset", args).await })
    };
    rig.until("the reset is taken", || rig.entry(1)["unsynced"] == false)
        .await;
    held.open();
    reset.await.unwrap().unwrap();
    rig.until("no own text is left", || {
        let entry = rig.entry(1);
        entry["own"] == false && entry["status"] == "none"
    })
    .await;
    let last = rig
        .server
        .hits()
        .into_iter()
        .rfind(|hit| hit.path == own_path(1))
        .unwrap();
    assert_eq!(last.method, "DELETE");
    assert_eq!(rig.server.count(&own_path(1)), 2);
}

#[tokio::test]
async fn pasting_yaml_or_enhanced_lrc_saves_synced_words_and_preserves_edit_text() {
    let yaml = "version: '1.0'\nlines:\n- text: alpha beta\n  start_ms: 1000\n  end_ms: 2200\n  words:\n  - text: 'alpha '\n    start_ms: 1000\n  - text: beta\n    start_ms: 1600\n";
    let expected_lrc = "[00:01.00]alpha beta";
    let expected_words = "[00:01.00]<00:01.00>alpha <00:01.60>beta<00:02.20>";
    let script = Script::default().on(&lyrics_path(1), [status(404)]).on(
        &format!("PUT {}", own_path(1)),
        [ok(&json!({
            "syncedLrc": expected_lrc,
            "syncedWords": expected_words,
            "plainText": null,
            "source": "user",
            "status": "found",
            "own": true,
        })
        .to_string())],
    );
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "none").await;

    rig.call("lyrics.paste", json!({ "urn": urn(1), "text": yaml }))
        .await;
    let sends = rig.hits_of("PUT", &own_path(1), 1).await;
    let body: serde_json::Value = serde_json::from_str(&sends[0].body).unwrap();
    assert_eq!(body["syncedLrc"], expected_lrc);
    assert_eq!(body["syncedWords"], expected_words);

    rig.until("word-synced own text lands", || {
        let entry = rig.entry(1);
        entry["unsynced"] == false
            && entry["own"] == true
            && entry["has_words"] == true
            && entry["lines"][0]["words"] == true
    })
    .await;
    assert_eq!(rig.edit(1), expected_words);
}
