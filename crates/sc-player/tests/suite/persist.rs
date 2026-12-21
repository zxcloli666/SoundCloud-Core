use crate::common;

use std::fs;

use common::{Script, current, ids, open, rig, slice, timing, track, track_json, tracks, urn};
use sc_player::{PitchMode, QueueContextKind, QueueOrigin, RepeatMode};
use serde_json::json;

#[tokio::test]
async fn the_player_comes_back_after_a_restart() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(2), Some(tracks(1..=5)), None);
    rig.player.add(tracks([9]), Some(QueueOrigin::Auto));
    rig.player.remove(1);
    rig.player.set_volume(42.0);
    rig.player.set_rate(1.25);
    rig.player.set_pitch_mode(PitchMode::Manual);
    rig.player.set_pitch(-2.0);
    rig.player.set_repeat(RepeatMode::All);
    rig.player.flush().await.unwrap();
    let root = rig.dir.path().to_owned();
    let server = rig.server;
    drop(rig.app);
    drop(rig.player);
    let (app, player) = open(&root, &server, timing()).await;
    assert_eq!(current(&player), Some(2));
    assert_eq!(ids(&player.tracks()), vec![1, 3, 4, 5, 9]);
    let queue = player.queue();
    assert_eq!(queue.index, Some(1));
    assert!(queue.detached);
    assert_eq!(queue.origins.get(&urn(9)), Some(&QueueOrigin::Auto));
    assert_eq!(queue.repeat, RepeatMode::All);
    let now = slice(&app, "player.now");
    assert_eq!(now["track"], urn(2));
    assert_eq!(now["playing"], false);
    assert_eq!(now["volume"], 42);
    assert_eq!(now["rate"], 1.25);
    assert_eq!(now["pitch"], -2.0);
    assert_eq!(now["pitch_mode"], "manual");
    player.advance();
    assert_eq!(current(&player), Some(3));
}

#[tokio::test]
async fn the_last_change_is_kept_when_the_app_goes_away() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player.set_volume(33.0);
    let root = rig.dir.path().to_owned();
    let server = rig.server;
    drop(rig.app);
    drop(rig.player);
    let (_app, player) = open(&root, &server, timing()).await;
    assert_eq!(player.now().volume, 33);
    assert_eq!(ids(&player.tracks()), vec![1, 2, 3]);
}

#[tokio::test]
async fn the_old_file_is_imported_once_and_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let old = json!({
        "state": {
            "volume": 64,
            "currentTrack": track_json(2),
            "queue": [track_json(1), track_json(2), track_json(3)],
            "queueOrigins": { urn(3): "auto" },
            "queueContext": { "kind": "likes" },
            "queueIndex": 1,
            "repeat": "one",
        },
        "version": 4,
    })
    .to_string();
    fs::write(data.join("sc-player.json"), &old).unwrap();
    let server = Script::default().serve().await;
    let (app, player) = open(dir.path(), &server, timing()).await;
    assert_eq!(current(&player), Some(2));
    assert_eq!(ids(&player.tracks()), vec![1, 2, 3]);
    let queue = player.queue();
    assert_eq!(queue.index, Some(1));
    assert_eq!(queue.repeat, RepeatMode::One);
    assert_eq!(
        queue.context.map(|context| context.kind),
        Some(QueueContextKind::Likes)
    );
    assert_eq!(player.now().volume, 64);
    player.set_volume(10.0);
    player.flush().await.unwrap();
    drop(app);
    drop(player);
    assert_eq!(
        fs::read_to_string(data.join("sc-player.json")).unwrap(),
        old
    );
    let (_app, player) = open(dir.path(), &server, timing()).await;
    assert_eq!(player.now().volume, 10);
}
