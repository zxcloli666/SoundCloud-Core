use crate::common;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use common::{
    Rig, Script, current, drain, expect, ids, quiet, rig, rig_with, slice, timing, track,
    track_json, tracks, ui_events, urn,
};
use sc_player::{
    Action, EndReason, PitchMode, PlaybackQuality, PlaybackSource, PlayerEvent, QUEUE_KEY,
    QueueContext, QueueContextKind, QueueOrigin, RepeatMode, Timing, TrackStart,
};
use serde_json::{Value, json};

#[tokio::test]
async fn playing_a_list_starts_the_track_and_publishes_it() {
    let rig = rig(Script::default()).await;
    let mut events = rig.player.subscribe();
    rig.player.play(track(2), Some(tracks(1..=4)), None);
    let started = drain(&mut events);
    let [
        PlayerEvent::Track(TrackStart {
            track,
            play_seq: 1,
            start,
            playing: true,
            fresh: true,
        }),
    ] = started.as_slice()
    else {
        panic!("unexpected events {started:?}");
    };
    assert_eq!(track.id, 2);
    assert_eq!(*start, 0.0);
    let now = slice(&rig.app, "player.now");
    assert_eq!(now["track"], urn(2));
    assert_eq!(now["playing"], true);
    assert_eq!(now["play_seq"], 1);
    let queue = slice(&rig.app, "player.queue");
    assert_eq!(queue["tracks"], json!([urn(1), urn(2), urn(3), urn(4)]));
    assert_eq!(queue["index"], 1);
}

#[tokio::test]
async fn pause_resume_and_toggle_announce_the_state() {
    let rig = rig(Script::default()).await;
    let mut events = rig.player.subscribe();
    rig.player.resume();
    rig.player.toggle();
    assert!(drain(&mut events).is_empty());
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    drain(&mut events);
    rig.player.pause();
    rig.player.pause();
    rig.player.resume();
    rig.player.toggle();
    assert_eq!(
        drain(&mut events),
        vec![
            PlayerEvent::Playing(false),
            PlayerEvent::Playing(true),
            PlayerEvent::Playing(false),
        ]
    );
    assert_eq!(slice(&rig.app, "player.now")["playing"], false);
}

#[tokio::test]
async fn next_and_prev_walk_the_queue() {
    let rig = rig(Script::default()).await;
    let mut events = rig.player.subscribe();
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player.next();
    rig.player.next();
    assert_eq!(current(&rig.player), Some(3));
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(2));
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(1));
    drain(&mut events);
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(drain(&mut events), vec![PlayerEvent::Seek(0.0)]);
}

#[tokio::test]
async fn prev_after_three_seconds_restarts_the_track() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player.next();
    rig.player.set_clock(10.0, true);
    let mut events = rig.player.subscribe();
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(2));
    assert_eq!(drain(&mut events), vec![PlayerEvent::Seek(0.0)]);
    assert!(rig.player.position() < 1.0);
    rig.player.set_audible_from(8.0);
    rig.player.seek(10.0);
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(1));
}

#[tokio::test]
async fn repeat_one_replays_at_the_end_but_next_moves_on() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    rig.player.set_repeat(RepeatMode::One);
    let mut events = rig.player.subscribe();
    rig.player.advance();
    let replay = drain(&mut events);
    assert!(matches!(
        replay.as_slice(),
        [PlayerEvent::Track(TrackStart { play_seq: 2, .. })]
    ));
    assert_eq!(current(&rig.player), Some(1));
    rig.player.next();
    assert_eq!(current(&rig.player), Some(2));
}

#[tokio::test]
async fn repeat_all_wraps_and_a_single_track_replays() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    rig.player.toggle_repeat();
    assert_eq!(slice(&rig.app, "player.queue")["repeat"], "all");
    rig.player.advance();
    rig.player.advance();
    assert_eq!(current(&rig.player), Some(1));
    rig.player.play(track(7), Some(tracks([7])), None);
    let mut events = rig.player.subscribe();
    rig.player.advance();
    assert_eq!(current(&rig.player), Some(7));
    assert!(matches!(
        drain(&mut events).as_slice(),
        [PlayerEvent::Track(TrackStart { play_seq: 5, .. })]
    ));
}

#[tokio::test]
async fn repeat_all_with_nothing_playable_stops() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    rig.player.set_repeat(RepeatMode::All);
    rig.player.set_disliked(HashSet::from([urn(1), urn(2)]));
    let mut events = rig.player.subscribe();
    rig.player.next();
    assert_eq!(
        drain(&mut events),
        vec![
            PlayerEvent::Playing(false),
            PlayerEvent::Ended(EndReason::Stopped)
        ]
    );
}

#[tokio::test]
async fn the_end_with_autoplay_off_pauses_and_says_why() {
    let rig = rig(Script::default()).await;
    rig.settings(json!({ "autoplay": false })).await;
    rig.player.play(track(2), Some(tracks(1..=2)), None);
    let mut events = rig.player.subscribe();
    let mut changes = rig.app.store().bus().subscribe();
    rig.player.advance();
    expect(&mut events, "ended", |event| {
        *event == PlayerEvent::Ended(EndReason::AutoplayOff)
    })
    .await;
    assert_eq!(current(&rig.player), Some(2));
    assert_eq!(slice(&rig.app, "player.now")["playing"], false);
    let ended: Vec<Value> = ui_events(&mut changes)
        .into_iter()
        .filter(|(name, _)| name == "player.queue_ended")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(ended, vec![json!({ "reason": "autoplay_off" })]);
    assert_eq!(rig.server.hits().len(), 0);
}

#[tokio::test]
async fn a_local_track_ends_without_asking_the_server() {
    let rig = rig(Script::default()).await;
    let mut local = track(5);
    local.urn = "local:tracks:5".into();
    rig.player.play(local, None, None);
    let mut events = rig.player.subscribe();
    rig.player.advance();
    expect(&mut events, "ended", |event| {
        *event == PlayerEvent::Ended(EndReason::Local)
    })
    .await;
    assert_eq!(rig.server.hits().len(), 0);
}

#[tokio::test]
async fn the_director_can_refuse_actions() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player
        .set_director(Some(Arc::new(|action| action == Action::Play)));
    rig.player.next();
    rig.player.advance();
    rig.player.prev();
    rig.player.seek(30.0);
    assert_eq!(current(&rig.player), Some(1));
    assert!(rig.player.position() < 1.0);
    rig.player.play(track(9), None, None);
    assert_eq!(current(&rig.player), Some(9));
    rig.player.set_director(Some(Arc::new(|_| false)));
    rig.player.play(track(8), None, None);
    rig.player.play_index(0);
    assert_eq!(current(&rig.player), Some(9));
    rig.player.set_director(None);
    rig.player.play_index(0);
    assert_eq!(current(&rig.player), Some(1));
}

#[tokio::test]
async fn disliked_and_hidden_tracks_are_skipped_but_play_when_picked() {
    let rig = rig(Script::default()).await;
    rig.player.set_disliked(HashSet::from([urn(2)]));
    rig.player
        .set_hidden(Some(Arc::new(|track: &sc_model::Track| track.id == 3)));
    rig.player.play(track(1), Some(tracks(1..=5)), None);
    let mut changes = rig.app.store().bus().subscribe();
    rig.player.next();
    assert_eq!(current(&rig.player), Some(4));
    let skipped: Vec<Value> = ui_events(&mut changes)
        .into_iter()
        .filter(|(name, _)| name == "player.skipped")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(
        skipped,
        vec![
            json!({ "urn": urn(2), "title": "track 2", "reason": "disliked" }),
            json!({ "urn": urn(3), "title": "track 3", "reason": "hidden" }),
        ]
    );
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(1));
    rig.player.play_index(1);
    assert_eq!(current(&rig.player), Some(2));
    rig.player.play(track(3), None, None);
    assert_eq!(current(&rig.player), Some(3));
}

#[tokio::test]
async fn the_clock_is_sent_on_changes_and_resynced_while_playing() {
    let rig = rig_with(
        Script::default(),
        Timing {
            resync: Duration::from_millis(60),
            ..timing()
        },
    )
    .await;
    let version = |rig: &Rig| rig.app.store().get("player.clock").unwrap().version;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    let clock = slice(&rig.app, "player.clock");
    assert_eq!(clock["pos"], 0.0);
    assert_eq!(clock["playing"], false);
    rig.player.set_clock(0.0, true);
    assert_eq!(slice(&rig.app, "player.clock")["playing"], true);
    let running = version(&rig);
    rig.player.tick(0.02);
    assert_eq!(version(&rig), running);
    quiet(80).await;
    rig.player.tick(rig.player.position() + 0.005);
    assert_eq!(version(&rig), running);
    rig.player.tick(rig.player.position() + 0.05);
    assert!(version(&rig) > running);
    rig.player.seek(42.0);
    assert_eq!(slice(&rig.app, "player.clock")["pos"], 42.0);
    rig.player.pause();
    let clock = slice(&rig.app, "player.clock");
    assert_eq!(clock["playing"], false);
    assert!(clock["pos"].as_f64().unwrap() >= 42.0);
    rig.player.set_rate(1.5);
    assert_eq!(slice(&rig.app, "player.clock")["rate"], 1.5);
}

#[tokio::test]
async fn sound_knobs_publish_the_slice_and_events() {
    let rig = rig(Script::default()).await;
    let mut events = rig.player.subscribe();
    rig.player.set_volume(50.4);
    rig.player.toggle_mute();
    assert_eq!(slice(&rig.app, "player.now")["volume"], 0);
    assert_eq!(slice(&rig.app, "player.now")["muted_volume"], 50);
    rig.player.toggle_mute();
    rig.player.set_volume(f64::NAN);
    rig.player.set_rate(1.5);
    rig.player.reset_rate();
    assert_eq!(
        drain(&mut events),
        vec![
            PlayerEvent::Volume(50),
            PlayerEvent::Volume(0),
            PlayerEvent::Volume(50),
            PlayerEvent::Speed {
                rate: 1.5,
                pitch: 7.0
            },
            PlayerEvent::Speed {
                rate: 1.0,
                pitch: 0.0
            },
        ]
    );
    rig.player.set_volume(0.0);
    rig.player.toggle_mute();
    assert_eq!(slice(&rig.app, "player.now")["volume"], 50);
}

#[tokio::test]
async fn speed_changes_in_one_step_and_is_clamped() {
    let rig = rig(Script::default()).await;
    let mut events = rig.player.subscribe();
    rig.player.set_speed(3.0, -20.0, PitchMode::Manual);
    assert_eq!(
        drain(&mut events),
        vec![PlayerEvent::Speed {
            rate: 2.0,
            pitch: -12.0
        }]
    );
    let now = slice(&rig.app, "player.now");
    assert_eq!(now["rate"], 2.0);
    assert_eq!(now["pitch"], -12.0);
    assert_eq!(now["pitch_mode"], "manual");
    rig.player.set_speed(f64::NAN, f64::NAN, PitchMode::Auto);
    assert_eq!(
        drain(&mut events),
        vec![PlayerEvent::Speed {
            rate: 1.0,
            pitch: 0.0
        }]
    );
}

#[tokio::test]
async fn moving_the_pitch_in_auto_mode_switches_to_manual() {
    let rig = rig(Script::default()).await;
    rig.player.set_rate(1.5);
    assert_eq!(slice(&rig.app, "player.now")["pitch_mode"], "auto");
    let mut events = rig.player.subscribe();
    rig.player.set_pitch(3.0);
    assert_eq!(
        drain(&mut events),
        vec![PlayerEvent::Speed {
            rate: 1.5,
            pitch: 3.0
        }]
    );
    let now = slice(&rig.app, "player.now");
    assert_eq!(now["pitch"], 3.0);
    assert_eq!(now["pitch_mode"], "manual");
}

#[tokio::test]
async fn the_ab_loop_goes_away_with_its_track() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    rig.player.ab_cycle(10.0);
    rig.player.ab_cycle(20.0);
    assert_eq!(
        slice(&rig.app, "player.now")["ab_loop"],
        json!({ "a": 10.0, "b": 20.0 })
    );
    let mut events = rig.player.subscribe();
    rig.player.next();
    assert!(drain(&mut events).contains(&PlayerEvent::AbLoop(None)));
    assert_eq!(slice(&rig.app, "player.now")["ab_loop"], Value::Null);
}

#[tokio::test]
async fn rpc_methods_drive_the_player() {
    let rig = rig(Script::default()).await;
    let list: Vec<Value> = (1..=4).map(track_json).collect();
    rig.app
        .dispatch(
            "player.play",
            json!({ "track": track_json(1), "queue": list, "context": { "kind": "playlist", "id": "soundcloud:playlists:5" } }),
        )
        .await
        .unwrap();
    rig.app.dispatch("player.next", Value::Null).await.unwrap();
    assert_eq!(current(&rig.player), Some(2));
    rig.app
        .dispatch(
            "player.queue_add_next",
            json!({ "tracks": [track_json(9)] }),
        )
        .await
        .unwrap();
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 9, 3, 4]);
    rig.app
        .dispatch("player.set_repeat", json!({ "mode": "one" }))
        .await
        .unwrap();
    let cleared = rig
        .app
        .dispatch("player.queue_clear", Value::Null)
        .await
        .unwrap();
    assert_eq!(cleared, json!(5));
    let undone = rig
        .app
        .dispatch("player.queue_undo_clear", Value::Null)
        .await
        .unwrap();
    assert_eq!(undone, json!(true));
    let queue = rig.player.queue();
    assert_eq!(queue.tracks.len(), 5);
    assert_eq!(queue.repeat, RepeatMode::One);
    assert_eq!(
        queue.context,
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("soundcloud:playlists:5".into())
        })
    );
    let refused = rig
        .app
        .dispatch("player.seek", json!({ "pos": 1.0, "extra": true }))
        .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_replacement_that_changes_nothing_leaves_the_queue_alone() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    let before = rig.player.tracks();
    let version = queue_version(&rig);
    rig.player.replace_tracks(tracks(1..=2));
    assert!(Arc::ptr_eq(&before[1], &rig.player.tracks()[1]));
    assert_eq!(queue_version(&rig), version);
    let mut renamed = track(2);
    renamed.title = "renamed".into();
    rig.player.replace_tracks(vec![track(1), renamed]);
    assert!(Arc::ptr_eq(&before[0], &rig.player.tracks()[0]));
    assert_eq!(rig.player.tracks()[1].title, "renamed");
    assert_ne!(queue_version(&rig), version);
}

fn queue_version(rig: &Rig) -> u64 {
    rig.app.store().get(QUEUE_KEY).unwrap().version
}

#[tokio::test]
async fn the_typescript_names_every_slice_and_method() {
    let rig = rig(Script::default()).await;
    let ts = rig.app.typescript();
    for name in [
        "player.now",
        "player.queue",
        "player.clock",
        "player.queue_ended",
        "player.skipped",
        "player.queue_add_next",
        "player.ab_nudge",
        "player.sleep",
        "sleep.start",
        "sleep.at_track_end",
        "sleep.cancel",
        "PlayerSleep",
        "ends_at",
        "PlayerNow",
        "PlayerQueue",
        "PlayerClock",
        "play_seq",
        "muted_volume",
        "play_next",
        "autoplay_off",
    ] {
        assert!(ts.contains(name), "missing {name}");
    }
    for name in ["playSeq", "mutedVolume", "playNext", "autoplayOff"] {
        assert!(!ts.contains(name), "camelCase {name}");
    }
}

fn snake_keys(value: &Value, path: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, inner) in fields {
                let at = format!("{path}.{key}");
                if key.chars().any(|c| c.is_ascii_uppercase()) {
                    found.push(at.clone());
                }
                snake_keys(inner, &at, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| snake_keys(item, path, found)),
        _ => {}
    }
}

#[tokio::test]
async fn the_slices_speak_snake_case() {
    let rig = rig(Script::default()).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=3)),
        Some(QueueContext {
            kind: QueueContextKind::ArtistWave,
            id: Some(urn(1)),
        }),
    );
    rig.player.add_next(tracks([9]));
    rig.player.add(tracks([8]), Some(QueueOrigin::Auto));
    rig.player.ab_cycle(1.0);
    rig.player.set_volume(0.0);
    rig.player
        .set_transport(Some(PlaybackQuality::Hq), Some(PlaybackSource::Storage));
    let mut found = Vec::new();
    for key in ["player.now", "player.queue", "player.clock"] {
        let value = slice(&rig.app, key);
        assert!(value.as_object().is_some_and(|fields| !fields.is_empty()));
        snake_keys(&value, key, &mut found);
    }
    assert!(found.is_empty(), "camelCase keys: {found:?}");
    let queue = slice(&rig.app, "player.queue");
    assert_eq!(queue["play_next"], 1);
    assert_eq!(queue["context"]["kind"], "artist_wave");
    let now = slice(&rig.app, "player.now");
    assert_eq!(now["muted_volume"], 70);
    assert_eq!(now["ab_loop"]["a"], 1.0);
}
