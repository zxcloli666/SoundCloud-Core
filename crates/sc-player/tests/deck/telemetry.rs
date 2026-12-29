use std::time::Duration;

use sc_player::RepeatMode;
use serde_json::Value;

use crate::rig::{rig, shelf, track, until, urn};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeat_one_writes_history_and_listened_each_cycle() {
    let rig = rig(shelf(&[(1, 1.5)])).await;
    rig.sign_in().await;
    rig.player.set_repeat(RepeatMode::One);
    rig.play(&[track(1, 1.5)]);

    until("two history rows across repeat cycles", || {
        rig.server.bodies("POST", "/history").len() >= 2
    })
    .await;
    let rows = rig.server.bodies("POST", "/history");
    assert_eq!(rows[0]["scTrackId"], urn(1));
    assert_eq!(rows[1]["scTrackId"], urn(1));
    let played_at_0 = rows[0]["playedAt"].as_str().unwrap();
    let played_at_1 = rows[1]["playedAt"].as_str().unwrap();
    assert!(played_at_0.ends_with('Z'), "{played_at_0}");
    assert!(played_at_1.ends_with('Z'), "{played_at_1}");

    until("listened reported for first repeat cycle", || {
        !rig.server.bodies("POST", "/history/h1/listened").is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn seeking_to_end_does_not_emit_full_play() {
    let rig = rig(shelf(&[(1, 10.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 10.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    rig.player.seek(8.5);
    until("track 1 ends", || {
        rig.slice("player.now")["playing"] == false
    })
    .await;
    rig.player.taste_landed().await;
    assert!(rig.events("full_play").is_empty());
    assert_eq!(rig.events("skip").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn seeking_past_seventy_percent_and_skipping_emits_skip_not_full_play() {
    let rig = rig(shelf(&[(1, 10.0), (2, 3.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 10.0), track(2, 3.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    rig.player.seek(8.0);
    until("engine seeks past 8 s", || rig.engine.position() >= 8.0).await;
    rig.player.next();
    until("track 2 plays", || rig.playing_file(2)).await;
    until("skip event sent", || !rig.events("skip").is_empty()).await;
    assert!(rig.events("full_play").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_telemetry_persists_across_reload_and_flushes_on_recovery() {
    let mut s = shelf(&[(1, 0.8)]);
    s.short_track_min_ms = Some(400);
    s.fail_history = Some(503);
    s.fail_events = Some(503);
    let rig = rig(s).await;
    rig.sign_in().await;
    rig.play(&[track(1, 0.8)]);

    until("track 1 finishes", || {
        rig.slice("player.now")["playing"] == false
    })
    .await;
    rig.player.taste_landed().await;
    until("failed history attempt recorded", || {
        !rig.server.bodies("POST", "/history").is_empty()
    })
    .await;
    let first_attempt = &rig.server.bodies("POST", "/history")[0];
    let original_played_at = first_attempt["playedAt"].as_str().unwrap().to_owned();
    assert!(rig.server.hits("POST", "/history/h1/listened").is_empty());

    rig.player.flush().await.unwrap();

    let rig = rig.reopen(&[]).await;
    {
        let mut guard = rig.shelf.lock().unwrap();
        guard.fail_history = None;
        guard.fail_events = None;
    }
    rig.sign_in().await;

    until("queued history flushed after reload", || {
        !rig.server.bodies("POST", "/history").is_empty()
    })
    .await;
    let flushed_history = &rig.server.bodies("POST", "/history")[0];
    assert_eq!(
        flushed_history["playedAt"],
        Value::String(original_played_at)
    );

    until("linked listenedMs flushed after history resolved", || {
        !rig.server.bodies("POST", "/history/h1/listened").is_empty()
    })
    .await;
    let listened_ms = rig.server.bodies("POST", "/history/h1/listened")[0]["listenedMs"]
        .as_u64()
        .unwrap();
    assert!(listened_ms >= 400, "expected >= 400, got {listened_ms}");

    until("queued full_play event flushed after reload", || {
        !rig.events("full_play").is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn non_retryable_4xx_telemetry_is_dropped_not_queued() {
    let mut s = shelf(&[(1, 0.8)]);
    s.short_track_min_ms = Some(400);
    s.fail_history = Some(400);
    s.fail_events = Some(422);
    let rig = rig(s).await;
    rig.sign_in().await;
    rig.play(&[track(1, 0.8)]);

    until("track 1 finishes", || {
        rig.slice("player.now")["playing"] == false
    })
    .await;
    rig.player.taste_landed().await;
    rig.player.flush().await.unwrap();

    let rig = rig.reopen(&[]).await;
    {
        let mut guard = rig.shelf.lock().unwrap();
        guard.fail_history = None;
        guard.fail_events = None;
    }
    rig.sign_in().await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert!(rig.server.hits("POST", "/history").is_empty());
    assert!(rig.events("full_play").is_empty());
}
