use std::time::Duration;

use sc_player::{PlayerEvent, VOLUME_START};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;

use crate::rig::{Rig, rig, shelf, track, until};

async fn start(rig: &Rig, seconds: f32) -> Receiver<PlayerEvent> {
    rig.play(&[track(1, seconds), track(2, seconds)]);
    until("track 1 plays", || rig.playing_file(1)).await;
    until("the engine plays", || rig.engine.is_playing()).await;
    rig.player.subscribe()
}

async fn call(rig: &Rig, method: &str, args: Value) {
    rig.app.dispatch(method, args).await.unwrap();
}

fn fades(events: &mut Receiver<PlayerEvent>) -> Vec<f64> {
    let mut found = Vec::new();
    loop {
        match events.try_recv() {
            Ok(PlayerEvent::Fade(gain)) => found.push(gain),
            Ok(_) | Err(TryRecvError::Lagged(_)) => {}
            Err(_) => return found,
        }
    }
}

async fn fade_between(events: &mut Receiver<PlayerEvent>, low: f64, high: f64) -> f64 {
    for _ in 0..500 {
        if let Some(gain) = fades(events).into_iter().find(|g| *g > low && *g <= high) {
            return gain;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no fade between {low} and {high}");
}

async fn quiet(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_timer_fades_pauses_and_gives_the_volume_back() {
    let rig = rig(shelf(&[(1, 30.0), (2, 30.0)])).await;
    let mut events = start(&rig, 30.0).await;
    rig.player.set_volume(55.0);
    rig.player.sleep_for(Duration::from_millis(1500));
    until("the timer pauses", || !rig.player.now().playing).await;
    until("the engine pauses", || !rig.engine.is_playing()).await;
    quiet(150).await;

    let seen = fades(&mut events);
    let (last, ramp) = seen.split_last().unwrap();
    assert_eq!(*last, 1.0);
    assert!(!ramp.is_empty(), "{seen:?}");
    assert!(ramp.iter().all(|gain| *gain < 0.02), "{seen:?}");
    assert!(ramp.windows(2).all(|pair| pair[1] <= pair[0]), "{seen:?}");
    assert_eq!(rig.player.now().volume, 55);
    assert_eq!(
        rig.slice("player.sleep"),
        json!({ "kind": null, "ends_at": null })
    );
    assert_eq!(rig.current(), Some(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_last_seconds_fade_by_the_square_of_the_time_left() {
    let rig = rig(shelf(&[(1, 30.0), (2, 30.0)])).await;
    let mut events = start(&rig, 30.0).await;
    call(&rig, "sleep.at_track_end", json!(null)).await;
    quiet(200).await;
    assert!(fades(&mut events).is_empty());

    rig.player.seek(20.0);
    fade_between(&mut events, 0.33, 4.0 / 9.0).await;
    rig.player.seek(25.0);
    fade_between(&mut events, 0.06, 1.0 / 9.0).await;
    assert_eq!(rig.player.now().volume, VOLUME_START);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_in_the_fade_gives_the_volume_back() {
    let rig = rig(shelf(&[(1, 30.0), (2, 30.0)])).await;
    let mut events = start(&rig, 30.0).await;
    call(&rig, "sleep.at_track_end", json!(null)).await;
    rig.player.seek(22.0);
    fade_between(&mut events, 0.0, 0.5).await;

    call(&rig, "sleep.cancel", json!(null)).await;
    fade_between(&mut events, 0.999, 1.0).await;
    quiet(400).await;
    assert!(fades(&mut events).is_empty());
    assert!(rig.player.now().playing);
    assert_eq!(
        rig.slice("player.sleep"),
        json!({ "kind": null, "ends_at": null })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn seeking_back_out_of_the_window_gives_the_volume_back() {
    let rig = rig(shelf(&[(1, 30.0), (2, 30.0)])).await;
    let mut events = start(&rig, 30.0).await;
    call(&rig, "sleep.at_track_end", json!(null)).await;
    rig.player.seek(24.0);
    fade_between(&mut events, 0.0, 0.5).await;

    rig.player.seek(2.0);
    fade_between(&mut events, 0.999, 1.0).await;
    quiet(400).await;
    assert!(fades(&mut events).is_empty());
    assert_eq!(rig.slice("player.sleep")["kind"], "track");
    assert!(rig.player.now().playing);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_track_end_pauses_and_does_not_start_the_next_track() {
    let rig = rig(shelf(&[(1, 3.0), (2, 3.0)])).await;
    rig.settings(json!({ "crossfade_sec": 1 })).await;
    let mut events = start(&rig, 3.0).await;
    call(&rig, "sleep.at_track_end", json!(null)).await;

    until("the music pauses", || !rig.player.now().playing).await;
    quiet(1200).await;
    assert_eq!(rig.current(), Some(1));
    assert!(!rig.player.now().playing);
    assert!(!rig.engine.is_playing());
    assert_eq!(fades(&mut events).last(), Some(&1.0));
    assert_eq!(
        rig.slice("player.sleep"),
        json!({ "kind": null, "ends_at": null })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_start_replaces_the_old_timer() {
    let rig = rig(shelf(&[(1, 30.0), (2, 30.0)])).await;
    start(&rig, 30.0).await;
    rig.player.sleep_for(Duration::from_millis(700));
    call(&rig, "sleep.start", json!({ "minutes": 30 })).await;
    quiet(1500).await;
    assert!(rig.player.now().playing);
    let sleep = rig.slice("player.sleep");
    assert_eq!(sleep["kind"], "time");
    let ends_at = sleep["ends_at"].as_u64().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!((ends_at + 3000).abs_diff(now + 30 * 60_000) < 6000);

    call(&rig, "sleep.at_track_end", json!(null)).await;
    assert_eq!(
        rig.slice("player.sleep"),
        json!({ "kind": "track", "ends_at": null })
    );
    call(&rig, "sleep.start", json!({ "minutes": 1 })).await;
    assert_eq!(rig.slice("player.sleep")["kind"], "time");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn minutes_outside_the_range_are_refused() {
    let rig = rig(shelf(&[(1, 30.0)])).await;
    for minutes in [0, 601] {
        let error = rig
            .app
            .dispatch("sleep.start", json!({ "minutes": minutes }))
            .await
            .unwrap_err();
        assert_eq!(error.code, "bad_minutes");
    }
    assert_eq!(
        rig.slice("player.sleep"),
        json!({ "kind": null, "ends_at": null })
    );
    call(&rig, "sleep.start", json!({ "minutes": 600 })).await;
    assert_eq!(rig.slice("player.sleep")["kind"], "time");
}
