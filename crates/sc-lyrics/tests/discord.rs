mod common;

use std::time::Duration;

use common::*;
use serde_json::json;

async fn line(rig: &Rig, want: Option<&str>) {
    let mut rx = rig.lyrics.discord_line();
    let want = want.map(str::to_owned);
    tokio::time::timeout(Duration::from_secs(30), rx.wait_for(|line| *line == want))
        .await
        .expect("the discord line never came")
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_discord_line_is_the_sung_text_only_when_the_setting_is_on() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.play(1);
    rig.player.resume();
    rig.at(11.0, false);
    assert_eq!(*rig.lyrics.discord_line().borrow(), None);
    rig.lyrics.set_discord(true);
    line(&rig, Some("first")).await;
    rig.at(15.0, false);
    line(&rig, None).await;
    rig.at(21.0, false);
    line(&rig, Some("second")).await;
    rig.lyrics.set_discord(false);
    line(&rig, None).await;
    rig.at(31.0, false);
    rig.call("lyrics.follow", json!({ "on": true })).await;
    rig.until("the active line moved", || {
        rig.active()["speech"] == json!(5)
    })
    .await;
    assert_eq!(*rig.lyrics.discord_line().borrow(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_player_shows_no_discord_line() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.lyrics.set_discord(true);
    rig.play(1);
    rig.player.resume();
    rig.at(11.0, false);
    line(&rig, Some("first")).await;
    rig.player.pause();
    line(&rig, None).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_blank_source_line_ends_the_sung_text() {
    let script = Script::default().on(
        &lyrics_path(1),
        [found("[00:10.00]sing\n[00:12.00]\n[00:30.00]again")],
    );
    let (rig, _dir) = rig(script).await;
    rig.lyrics.set_discord(true);
    rig.play(1);
    rig.player.resume();
    rig.at(10.5, false);
    line(&rig, Some("sing")).await;
    rig.at(13.0, false);
    line(&rig, None).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pending_track_is_polled_quietly_for_discord() {
    let script = Script::default().on(&lyrics_path(1), [pending(), pending(), found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.lyrics.set_discord(true);
    rig.play(1);
    rig.player.resume();
    rig.at(11.0, false);
    line(&rig, Some("first")).await;
    assert!(rig.server.count(&lyrics_path(1)) >= 3);
}
