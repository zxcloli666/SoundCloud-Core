use std::time::Duration;

use crate::rig::{rig, shelf, track, until};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_and_resume_drive_the_engine_and_the_clock() {
    let rig = rig(shelf(&[(1, 8.0)])).await;
    rig.play(&[track(1, 8.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;
    until("the engine plays", || rig.engine.is_playing()).await;

    rig.player.pause();
    until("the engine pauses", || !rig.engine.is_playing()).await;
    until("the clock stops", || {
        rig.slice("player.clock")["playing"] == false
    })
    .await;
    let held = rig.engine.position();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!((rig.engine.position() - held).abs() < 0.05);

    rig.player.resume();
    until("the engine plays again", || rig.engine.is_playing()).await;
    until("time moves again", || rig.engine.position() > held + 0.2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_player_loads_without_playing_and_starts_where_it_was() {
    let rig = rig(shelf(&[(1, 8.0)])).await;
    rig.player.play(track(1, 8.0), None, None);
    rig.player.pause();
    until("track 1 is loaded", || rig.playing_file(1)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!rig.engine.is_playing());

    rig.player.seek(3.0);
    rig.player.resume();
    until("time moves from 3 s", || rig.engine.position() > 3.2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_rate_reaches_the_engine() {
    let rig = rig(shelf(&[(1, 8.0)])).await;
    rig.play(&[track(1, 8.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    rig.player.set_rate(1.5);
    until("the engine speeds up", || {
        (rig.engine.playback_rate() - 1.5).abs() < 0.01
    })
    .await;
}
