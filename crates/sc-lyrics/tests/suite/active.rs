use crate::common;

use common::*;
use serde_json::{Value, json};

const WORDS: &str =
    "[00:10.00]<00:10.00>one <00:11.00>two <00:12.00>three<00:13.00>\n[00:20.00]end";

fn row(rig: &Rig, id: i64, text: &str) -> usize {
    rig.entry(id)["lines"]
        .as_array()
        .unwrap()
        .iter()
        .position(|line| line["text"] == text)
        .unwrap()
}

async fn follow(rig: &Rig, id: i64) {
    rig.call("lyrics.follow", json!({ "on": true })).await;
    rig.play(id);
    rig.until("the lyrics of the playing track show", || {
        rig.active()["track"] == json!(urn(id)) && rig.entry(id)["status"] == "synced"
    })
    .await;
}

#[tokio::test]
async fn the_active_line_follows_the_position_a_seek_and_a_track_change() {
    let script = Script::default()
        .on(&lyrics_path(1), [found(SONG)])
        .on(&lyrics_path(2), [found("[00:05.00]other")]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    rig.line_is(None).await;
    let first = row(&rig, 1, "first");
    let second = row(&rig, 1, "second");
    rig.at(11.0, false);
    rig.line_is(Some(first)).await;
    assert_eq!(rig.active()["speech"], first);
    rig.at(15.0, false);
    rig.line_is(Some(first + 1)).await;
    assert_eq!(rig.active()["speech"], first);
    rig.at(21.0, false);
    rig.line_is(Some(second)).await;
    rig.player.seek(11.0);
    rig.line_is(Some(first)).await;
    rig.play(2);
    rig.until("the second track is active", || {
        rig.active()["track"] == json!(urn(2))
    })
    .await;
    rig.until("its lyrics are in", || rig.entry(2)["status"] == "synced")
        .await;
    rig.at(6.0, false);
    rig.line_is(Some(row(&rig, 2, "other"))).await;
}

#[tokio::test]
async fn a_running_clock_moves_the_line_by_itself_and_a_rate_change_is_honoured() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    let second = row(&rig, 1, "second");
    rig.player.set_rate(2.0);
    rig.at(19.9, true);
    rig.line_is(Some(second)).await;
    rig.at(31.0, false);
    rig.line_is(Some(row(&rig, 1, "third"))).await;
}

#[tokio::test]
async fn the_slice_is_not_rewritten_while_the_line_stays_the_same() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    rig.at(11.0, false);
    rig.line_is(Some(row(&rig, 1, "first"))).await;
    let mut changes = rig.changes();
    rig.at(11.1, false);
    rig.at(11.2, false);
    rig.at(11.3, false);
    rig.at(21.0, false);
    rig.line_is(Some(row(&rig, 1, "second"))).await;
    assert_eq!(writes(&mut changes, "lyrics.active"), 1);
}

#[tokio::test]
async fn the_active_word_follows_the_setting() {
    let script = Script::default().on(&lyrics_path(1), [found(WORDS)]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    let one = row(&rig, 1, "one two three");
    rig.at(11.5, false);
    rig.until("word 1", || rig.active()["word"] == json!(1))
        .await;
    assert_eq!(rig.active()["line"], one);
    rig.at(12.5, false);
    rig.until("word 2", || rig.active()["word"] == json!(2))
        .await;
    rig.at(13.5, false);
    rig.until("no word after the last", || {
        rig.active()["word"] == Value::Null
    })
    .await;
    rig.call("settings.patch", json!({ "lyrics_highlight": "line" }))
        .await;
    rig.at(11.5, false);
    rig.line_is(Some(one)).await;
    assert_eq!(rig.active()["word"], Value::Null);
}

#[tokio::test]
async fn the_offset_moves_the_line_boundaries() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    let first = row(&rig, 1, "first");
    rig.at(11.0, false);
    rig.line_is(Some(first)).await;
    rig.call(
        "lyrics.set_offset",
        json!({ "urn": urn(1), "seconds": 2.0 }),
    )
    .await;
    rig.until("the line left", || rig.active()["line"] != json!(first))
        .await;
    assert_ne!(rig.active()["line"], json!(first));
    rig.at(12.5, false);
    rig.until("the line is back", || rig.active()["line"] == json!(first))
        .await;
}

#[tokio::test]
async fn disabling_follow_clears_and_stops_the_active_lyrics_timeline() {
    let script = Script::default()
        .on(&lyrics_path(1), [found(SONG)])
        .on(&lyrics_path(2), [found("[00:05.00]other")]);
    let (_dir, rig) = rig(script).await;
    follow(&rig, 1).await;
    let first = row(&rig, 1, "first");
    rig.at(11.0, false);
    rig.line_is(Some(first)).await;
    assert_eq!(rig.active()["speech"], json!(first));

    rig.call("lyrics.follow", json!({ "on": false })).await;
    rig.until("active timeline clears", || {
        let active = rig.active();
        active["line"] == Value::Null
            && active["speech"] == Value::Null
            && active["word"] == Value::Null
            && active["rev"] == json!(0)
    })
    .await;

    let mut changes = rig.changes();
    rig.at(21.0, false);
    rig.at(31.0, false);
    rig.play(2);
    rig.until("track changed while unfollowed", || {
        rig.active()["track"] == json!(urn(2))
    })
    .await;
    assert_eq!(rig.active()["line"], Value::Null);
    assert_eq!(rig.server.count(&lyrics_path(2)), 0);
    assert_eq!(writes(&mut changes, "lyrics.active"), 1);

    rig.call("lyrics.follow", json!({ "on": true })).await;
    rig.until("lyrics fetch resumes on follow", || {
        rig.entry(2)["status"] == "synced"
    })
    .await;
    rig.at(6.0, false);
    rig.line_is(Some(row(&rig, 2, "other"))).await;
}
