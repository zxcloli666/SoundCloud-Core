use crate::common;

use common::{Script, rig, urn};
use sc_model::Track;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn save_track_works_from_offline_index_without_online_entities() {
    let rig = rig(Script::default()).await;
    let track_urn = urn(42);
    let audio_dir = rig.dir.path().join("cache").join("audio_liked");
    std::fs::create_dir_all(&audio_dir).unwrap();
    let cached = audio_dir.join("soundcloud_tracks_42.audio");
    std::fs::write(&cached, vec![0x44u8; 8192]).unwrap();

    let track: Track = serde_json::from_value(json!({
        "id": 42,
        "urn": track_urn,
        "title": "Offline Song",
        "duration": 180_000,
        "user": { "id": 7, "urn": "soundcloud:users:7", "username": "Offline Artist" }
    }))
    .unwrap();
    rig.cache.offline_remember_tracks(vec![track]);

    let names = rig.library.save_names(&track_urn).expect("names");
    assert_eq!(names.audio, "Offline Artist - Offline Song.m4a");

    let dest = rig.dir.path().join("exported.m4a");
    rig.picker.answer([dest.clone()]);
    let saved = rig
        .call("library.save_track_pick", json!({ "urn": track_urn }))
        .await;
    assert_eq!(saved, json!(dest.to_string_lossy()));
    assert_eq!(std::fs::read(&dest).unwrap().len(), 8192);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn save_track_refuses_unknown_track_even_when_cached_file_exists() {
    let rig = rig(Script::default()).await;
    let track_urn = urn(99);
    let audio_dir = rig.dir.path().join("cache").join("audio");
    std::fs::create_dir_all(&audio_dir).unwrap();
    let cached = audio_dir.join("soundcloud_tracks_99.audio");
    std::fs::write(&cached, vec![0x55u8; 8192]).unwrap();

    assert!(rig.library.save_names(&track_urn).is_none());

    let dest = rig.dir.path().join("unknown.m4a");
    let err = rig
        .library
        .save_track(&track_urn, &dest)
        .await
        .expect_err("must refuse unknown track");
    assert_eq!(err.code, "unknown_track");
    assert!(!dest.exists());
}
