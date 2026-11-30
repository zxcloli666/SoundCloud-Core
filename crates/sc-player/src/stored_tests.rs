use std::fs;

use serde_json::json;

use crate::fixtures::{ids, list, queue_of, track, urn};
use crate::legacy::import;
use crate::state::State;
use crate::stored::{QUEUE_BEHIND, QUEUE_WINDOW, Stored};
use crate::types::{PitchMode, QueueContextKind, QueueOrigin, RepeatMode};

fn state_with(queue: crate::queue::Queue) -> State {
    State {
        queue,
        ..State::default()
    }
}

fn old_file(version: u32, state: serde_json::Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let body = json!({ "state": state, "version": version });
    fs::write(dir.path().join("sc-player.json"), body.to_string()).unwrap();
    dir
}

fn track_json(id: i64) -> serde_json::Value {
    serde_json::to_value(track(id)).unwrap()
}

#[test]
fn the_saved_window_is_thirty_behind_and_three_hundred_long() {
    let mut queue = queue_of(1..=500, 100);
    queue.origins.insert(urn(50), QueueOrigin::Auto);
    queue.origins.insert(urn(80), QueueOrigin::Added);
    queue.origins.insert(urn(450), QueueOrigin::Auto);
    let stored = Stored::of(&state_with(queue));
    assert_eq!(stored.queue.len(), QUEUE_WINDOW);
    assert_eq!(stored.queue[0].id, 101 - QUEUE_BEHIND as i64);
    assert_eq!(stored.index, Some(QUEUE_BEHIND));
    assert_eq!(stored.queue[QUEUE_BEHIND].id, 101);
    assert_eq!(stored.origins.len(), 1);
    assert_eq!(stored.origins.get(&urn(80)), Some(&QueueOrigin::Added));
}

#[test]
fn a_short_queue_is_saved_whole() {
    let stored = Stored::of(&state_with(queue_of(1..=10, 3)));
    assert_eq!(ids(&stored.queue), (1..=10).collect::<Vec<_>>());
    assert_eq!(stored.index, Some(3));
    let stored = Stored::of(&state_with(queue_of(1..=10, 0)));
    assert_eq!(stored.index, Some(0));
}

#[test]
fn the_shuffle_order_survives_a_restart() {
    fastrand::seed(9);
    let mut queue = queue_of(1..=40, 0);
    queue.toggle_shuffle(Some(&urn(1)));
    let shuffled = ids(&queue.tracks);
    let restored = Stored::of(&state_with(queue)).into_state();
    assert!(restored.queue.shuffle);
    assert_eq!(ids(&restored.queue.tracks), shuffled);
    let mut restored = restored.queue;
    restored.toggle_shuffle(Some(&urn(1)));
    assert_eq!(ids(&restored.tracks), (1..=40).collect::<Vec<_>>());
    assert_eq!(restored.index, Some(0));
}

#[test]
fn a_saved_state_comes_back_as_it_was() {
    let mut state = state_with(queue_of(1..=5, 4));
    state.queue.remove(4);
    state.current = Some(list([5]).remove(0));
    state.volume = 42;
    state.volume_before_mute = 90;
    state.rate = 1.25;
    state.pitch = -2.0;
    state.pitch_mode = PitchMode::Manual;
    state.queue.repeat = RepeatMode::All;
    let restored = Stored::of(&state).into_state();
    assert_eq!(ids(&restored.queue.tracks), vec![1, 2, 3, 4]);
    assert_eq!(restored.queue.index, Some(4));
    assert!(restored.queue.detached);
    assert_eq!(restored.current.map(|track| track.id), Some(5));
    assert_eq!(restored.volume, 42);
    assert_eq!(restored.volume_before_mute, 90);
    assert_eq!(restored.rate, 1.25);
    assert_eq!(restored.pitch, -2.0);
    assert_eq!(restored.pitch_mode, PitchMode::Manual);
    assert_eq!(restored.queue.repeat, RepeatMode::All);
    assert!(!restored.playing);
}

#[test]
fn a_broken_saved_index_is_dropped() {
    let stored = Stored {
        queue: list(1..=3),
        index: Some(7),
        ..Stored::default()
    };
    assert_eq!(stored.into_state().queue.index, None);
}

#[test]
fn the_old_file_of_the_current_version_is_read_as_is() {
    let dir = old_file(
        4,
        json!({
            "volume": 64,
            "volumeBeforeMute": 80,
            "currentTrack": track_json(2),
            "queue": [track_json(1), track_json(2), track_json(3)],
            "queueOrigins": { urn(3): "auto", urn(1): "nonsense" },
            "queueContext": { "kind": "artistWave" },
            "queueIndex": 1,
            "shuffle": true,
            "repeat": "one",
            "playbackRate": 1.5,
            "pitchSemitones": 3,
            "pitchControlMode": "manual",
        }),
    );
    let stored = import(dir.path()).unwrap();
    assert_eq!(stored.volume, 64);
    assert_eq!(stored.volume_before_mute, 80);
    assert_eq!(stored.current.map(|track| track.id), Some(2));
    assert_eq!(ids(&stored.queue), vec![1, 2, 3]);
    assert_eq!(stored.index, Some(1));
    assert_eq!(stored.origins.len(), 1);
    assert_eq!(stored.origins.get(&urn(3)), Some(&QueueOrigin::Auto));
    assert_eq!(
        stored.context.map(|context| context.kind),
        Some(QueueContextKind::ArtistWave)
    );
    assert!(stored.shuffle);
    assert_eq!(stored.repeat, RepeatMode::One);
    assert_eq!(stored.rate, 1.5);
    assert_eq!(stored.pitch, 3.0);
    assert_eq!(stored.pitch_mode, PitchMode::Manual);
    assert!(dir.path().join("sc-player.json").exists());
}

#[test]
fn the_previous_version_keeps_its_loudness_and_everything_else() {
    let dir = old_file(
        3,
        json!({ "volume": 36, "volumeBeforeMute": 81, "shuffle": true }),
    );
    let stored = import(dir.path()).unwrap();
    assert_eq!(stored.volume, 60);
    assert_eq!(stored.volume_before_mute, 90);
    assert!(stored.shuffle);
}

#[test]
fn the_previous_version_prefers_its_exact_ear_volume() {
    let dir = old_file(
        3,
        json!({ "volume": 25, "volumeBeforeMute": 120, "earVolume": 51, "earVolumeBeforeMute": 120 }),
    );
    let stored = import(dir.path()).unwrap();
    assert_eq!(stored.volume, 51);
    assert_eq!(stored.volume_before_mute, 120);
}

#[test]
fn an_empty_old_file_leaves_the_defaults_alone() {
    let dir = old_file(3, json!({}));
    let stored = import(dir.path()).unwrap();
    assert_eq!(stored, Stored::default());
}

#[test]
fn older_and_newer_files_are_not_imported() {
    assert!(import(old_file(2, json!({ "volume": 10 })).path()).is_none());
    assert!(import(old_file(5, json!({ "volume": 10 })).path()).is_none());
    let dir = tempfile::tempdir().unwrap();
    assert!(import(dir.path()).is_none());
    fs::write(dir.path().join("sc-player.json"), "{ not json").unwrap();
    assert!(import(dir.path()).is_none());
}

#[test]
fn a_broken_old_track_is_dropped_and_the_index_follows() {
    let dir = old_file(
        4,
        json!({
            "queue": [track_json(1), { "id": "bad" }, track_json(3), track_json(4)],
            "queueIndex": 2,
        }),
    );
    let stored = import(dir.path()).unwrap();
    assert_eq!(ids(&stored.queue), vec![1, 3, 4]);
    assert_eq!(stored.index, Some(1));
    let dir = old_file(
        4,
        json!({ "queue": [track_json(1), { "id": "bad" }], "queueIndex": 1 }),
    );
    assert_eq!(import(dir.path()).unwrap().index, None);
}
