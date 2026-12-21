#![allow(dead_code)]

#[path = "deck/answers.rs"]
mod answers;
#[path = "deck/rig.rs"]
mod rig;
#[path = "deck/server.rs"]
mod server;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sc_player::{Action, PitchMode};
use serde_json::json;
use tokio::sync::Notify;

use crate::rig::{Shelf, rig, shelf, track, until, urn};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_gate_holds_playback_and_seeks_to_returned_position() {
    let rig = rig(shelf(&[(1, 8.0)])).await;
    rig.sign_in().await;

    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(Notify::new());
    let entered_gate = entered.clone();
    let release_gate = release.clone();
    rig.player.set_start_gate(Some(Arc::new(move |_urn| {
        let entered = entered_gate.clone();
        let release = release_gate.clone();
        Box::pin(async move {
            entered.store(true, Ordering::SeqCst);
            release.notified().await;
            Some(3.0)
        })
    })));

    rig.play(&[track(1, 8.0)]);
    until("gate entered", || entered.load(Ordering::SeqCst)).await;
    assert!(!rig.engine.is_playing());
    assert_eq!(rig.deck()["loading"], true);

    release.notify_one();
    until("track 1 playing after gate", || {
        rig.playing_file(1) && rig.engine.is_playing()
    })
    .await;
    until("engine past 3 s", || rig.engine.position() >= 2.9).await;
    assert!(rig.engine.is_playing());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guest_director_holds_end_blocks_controls_and_preserves_pitch_on_nudge() {
    let rig = rig(shelf(&[(1, 6.0), (2, 4.0), (3, 1.0)])).await;
    rig.sign_in().await;

    rig.play(&[track(1, 6.0), track(2, 4.0)]);
    until("track 1 playing", || rig.playing_file(1)).await;
    let history_before_restore = rig.server.hits("POST", "/history").len();

    let saved = rig.player.take_saved_queue();
    rig.player.set_director(Some(Arc::new(|_| false)));

    rig.player.pause();
    assert_eq!(rig.slice("player.now")["playing"], true);
    rig.player.set_rate(1.5);
    assert_eq!(rig.slice("player.now")["rate"], 1.0);

    rig.player.room_set_rate(1.25);
    assert_eq!(rig.slice("player.now")["rate"], 1.25);

    rig.player.set_rate_nudge(1.02);
    until("engine rate nudged with pitch compensated", || {
        (rig.engine.playback_rate() - 1.275).abs() < 0.005
            && (rig.engine.pitch_ratio() - (1.0 / 1.02)).abs() < 0.005
    })
    .await;
    assert_eq!(rig.slice("player.now")["rate"], 1.25);

    rig.player.set_pitch_mode(PitchMode::Manual);
    rig.player.set_pitch(0.0);
    until("manual pitch compensates effective rate", || {
        (rig.engine.pitch_ratio() - (1.0 / 1.275)).abs() < 0.005
    })
    .await;
    rig.player.set_pitch_mode(PitchMode::Auto);
    rig.player.set_rate_nudge(1.0);

    rig.player
        .room_follow_track(track(2, 4.0), None, true, Some(100));
    until("track 2 playing", || rig.playing_file(2)).await;
    rig.player.room_align(2.0);
    until("engine aligned past 2 s", || rig.engine.position() >= 1.9).await;
    assert!(rig.events("seek").is_empty());

    rig.player
        .room_follow_track(track(3, 1.0), Some(track(2, 4.0)), true, None);
    until("track 3 playing", || rig.playing_file(3)).await;
    until("track 3 ended without advancing", || {
        !rig.engine.is_playing() && rig.current() == Some(3)
    })
    .await;
    assert_eq!(rig.current(), Some(3));

    rig.player.set_rate_nudge(1.02);
    let history_before = rig.server.hits("POST", "/history").len();
    rig.player.restore_saved_queue(saved);
    rig.player.set_director(None);
    assert_eq!(rig.current(), Some(1));
    assert_eq!(rig.slice("player.now")["playing"], false);
    assert_eq!(rig.slice("player.now")["rate"], 1.0);
    assert_eq!(rig.slice("player.queue")["tracks"], json!([urn(1), urn(2)]));
    until("nudge cleared on engine", || {
        (rig.engine.playback_rate() - 1.0).abs() < 0.01
            && (rig.engine.pitch_ratio() - 1.0).abs() < 0.005
    })
    .await;
    until("restored track loaded paused", || rig.playing_file(1)).await;
    assert_eq!(rig.server.hits("POST", "/history").len(), history_before);
    assert!(history_before >= history_before_restore);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn room_crossfade_survives_zero_seek_gate_and_empty_restore_clears_deck() {
    let rig = rig(shelf(&[(1, 6.0), (2, 6.0)])).await;
    rig.sign_in().await;
    rig.settings(json!({ "crossfade_sec": 2 })).await;

    let saved_empty = rig.player.take_saved_queue();
    rig.player
        .set_start_gate(Some(Arc::new(|_| Box::pin(async { Some(0.0) }))));
    rig.player.set_room_crossfade(false);
    rig.player.set_director(Some(Arc::new(|_| false)));

    rig.player
        .room_follow_track(track(1, 6.0), Some(track(2, 6.0)), true, None);
    until("track 1 plays and track 2 preloaded", || {
        rig.playing_file(1)
            && rig.engine.is_playing()
            && rig.cache.get_cache_entry(&urn(2)).is_some()
    })
    .await;

    rig.player
        .room_follow_track(track(2, 6.0), None, true, Some(2_000));
    until("track 2 plays with active crossfade", || {
        rig.playing_file(2) && rig.engine.is_crossfading()
    })
    .await;

    rig.player.set_start_gate(None);
    rig.player.set_director(None);
    rig.player.restore_saved_queue(saved_empty);
    until("engine stopped and deck cleared", || {
        !rig.engine.has_track() && rig.deck()["file"].is_null()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn director_blocks_autopilot_top_up_and_queue_rpcs() {
    let mut s = shelf(&[(1, 8.0), (2, 8.0), (3, 8.0)]);
    s.top_up_delay = Some(Duration::from_millis(20));
    s.related = Some(json!({ "collection": [track(3, 8.0)] }));
    let rig = rig(s).await;
    rig.sign_in().await;
    rig.settings(json!({ "autoplay": true })).await;

    rig.player.set_director(Some(Arc::new(|action| {
        action != Action::Control && action != Action::Advance
    })));
    rig.player
        .room_follow_track(track(1, 8.0), Some(track(2, 8.0)), true, None);
    until("track 1 plays", || rig.playing_file(1)).await;

    for (method, args) in [
        ("player.set_queue", json!({ "tracks": [track(3, 8.0)] })),
        ("player.queue_add", json!({ "tracks": [track(3, 8.0)] })),
        (
            "player.queue_add_next",
            json!({ "tracks": [track(3, 8.0)] }),
        ),
        ("player.queue_add_end", json!({ "tracks": [track(3, 8.0)] })),
        ("player.queue_remove", json!({ "index": 1 })),
        ("player.queue_move", json!({ "from": 0, "to": 1 })),
        ("player.queue_clear", json!(null)),
        ("player.queue_undo_clear", json!(null)),
        ("player.toggle_shuffle", json!(null)),
        ("player.set_shuffle", json!({ "on": true })),
        ("player.toggle_repeat", json!(null)),
        ("player.set_repeat", json!({ "mode": "all" })),
        (
            "player.set_context",
            json!({ "context": { "kind": "similar" } }),
        ),
    ] {
        rig.app.dispatch(method, args).await.unwrap();
    }

    let related_hits = || {
        rig.server
            .hits("GET", "/tracks/soundcloud:tracks:1/related")
            .len()
            + rig.server.hits("GET", "/wave").len()
    };
    let queue = rig.slice("player.queue");
    assert_eq!(queue["tracks"], json!([urn(1), urn(2)]));
    assert_eq!(queue["shuffle"], false);
    assert_eq!(queue["repeat"], "off");
    assert_eq!(related_hits(), 0);

    rig.player.set_director(None);
    rig.play(&[track(1, 8.0)]);
    until("autopilot tops up once director removed", || {
        rig.slice("player.queue")["tracks"]
            .as_array()
            .is_some_and(|list| list.contains(&json!(urn(3))))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn room_crossfade_flag_controls_auto_crossfade_under_start_gate() {
    let rig = rig(Shelf {
        seconds: [(1, 3.0), (2, 3.0)].into_iter().collect(),
        ..Shelf::default()
    })
    .await;
    rig.sign_in().await;
    rig.settings(json!({ "crossfade_sec": 1 })).await;
    rig.player
        .set_start_gate(Some(Arc::new(|_| Box::pin(async { None }))));
    rig.player.set_room_crossfade(true);
    rig.player
        .set_director(Some(Arc::new(|action| action != Action::Skip)));

    rig.play(&[track(1, 3.0), track(2, 3.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;
    until("track 2 advances with crossfade", || {
        rig.current() == Some(2)
    })
    .await;
    until("track 2 plays", || rig.playing_file(2)).await;
}
