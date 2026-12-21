use crate::common;

use std::fs;

use sc_audio::{Engine, EngineConfig, Input, LoadOptions};
use sc_local::{LIBRARY_KEY, TRACK_FAMILY, VIEW_KEY, covers_dir, local_urn, track_id_for_path};
use sc_player::LocalFiles;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_detection_forget_covers_and_local_files_port() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();

    let png = common::minimal_png();
    let flac = music.join("track.flac");
    fs::write(
        &flac,
        common::flac_bytes(44_100, 44_100, &[("TITLE", "Vanish")], Some(&png)),
    )
    .unwrap();
    let keep = music.join("keep.wav");
    fs::write(&keep, common::wav_bytes(1.0)).unwrap();

    rig.local
        .import_paths(vec![flac.clone(), keep.clone()])
        .await
        .unwrap();
    let flac_id = track_id_for_path(&flac);
    let flac_urn = local_urn(&flac_id);
    let keep_urn = local_urn(&track_id_for_path(&keep));

    let cover_file = covers_dir(&rig.dir.path().join("data")).join(format!("{flac_id}.png"));
    assert!(cover_file.is_file());

    assert_eq!(rig.local.path(&flac_urn).await, Some(flac.clone()));
    assert_eq!(
        rig.local.path("local:tracks:00000000000000000000").await,
        None
    );

    fs::remove_file(&flac).unwrap();
    let missing = rig
        .app
        .dispatch("local.check_missing", Value::Null)
        .await
        .unwrap();
    assert_eq!(missing, json!([flac_urn]));
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["missing_count"], 1);
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["playable_count"], 1);
    assert_eq!(
        common::slice(&rig.app, LIBRARY_KEY)["rail_urns"],
        json!([keep_urn])
    );
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{flac_urn}"))["missing"],
        true
    );

    rig.app
        .dispatch("local.set_filter", json!({ "filter": "missing" }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([flac_urn])
    );
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["playable_urns"],
        json!([])
    );

    let v_before = common::slice_version(&rig.app, LIBRARY_KEY);
    rig.app
        .dispatch("local.check_missing", Value::Null)
        .await
        .unwrap();
    assert_eq!(common::slice_version(&rig.app, LIBRARY_KEY), v_before);

    rig.app
        .dispatch("local.remove_tracks", json!({ "ids": [flac_urn] }))
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 1);
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["missing_count"], 0);

    tokio::task::yield_now().await;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while cover_file.exists() && tokio::time::Instant::now() < deadline {
        tokio::task::yield_now().await;
    }
    assert!(!cover_file.exists(), "cover file must be deleted on forget");

    rig.local.missing(&keep_urn);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{keep_urn}"))["missing"],
        true
    );
    rig.local.duration(&keep_urn, 4.25);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{keep_urn}"))["duration_ms"],
        4250
    );
    let dur_v = common::slice_version(&rig.app, &format!("{TRACK_FAMILY}{keep_urn}"));
    rig.local.duration(&keep_urn, 4.5);
    assert_eq!(
        common::slice_version(&rig.app, &format!("{TRACK_FAMILY}{keep_urn}")),
        dur_v
    );
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{keep_urn}"))["missing"],
        false
    );
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["missing_count"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_track_that_loads_again_clears_missing_even_without_duration_delta() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let wav = music.join("reappear.wav");
    fs::write(&wav, common::wav_bytes(2.0)).unwrap();

    rig.local.import_paths(vec![wav.clone()]).await.unwrap();
    let urn = local_urn(&track_id_for_path(&wav));

    rig.local.missing(&urn);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{urn}"))["missing"],
        true
    );
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["missing_count"], 1);
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["playable_urns"],
        json!([])
    );

    rig.local.duration(&urn, 2.0);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{urn}"))["missing"],
        false
    );
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["missing_count"], 0);
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["playable_urns"],
        json!([urn])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_automatically_detects_missing_files() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let song = music.join("gone.wav");
    fs::write(&song, common::wav_bytes(1.0)).unwrap();
    let urn = local_urn(&track_id_for_path(&song));

    {
        let rig = common::build_rig_in(dir, false, false);
        rig.local.import_paths(vec![song.clone()]).await.unwrap();
        rig.local.flush().await.unwrap();
        fs::remove_file(&song).unwrap();

        let dir = rig.dir;
        drop(rig.app);
        drop(rig.local);

        let restarted = common::build_rig_in(dir, true, false);
        let lib =
            common::wait_slice(&restarted.app, LIBRARY_KEY, |v| v["missing_count"] == 1).await;
        assert_eq!(lib["playable_count"], 0);
        assert_eq!(
            common::slice(&restarted.app, &format!("{TRACK_FAMILY}{urn}"))["missing"],
            true
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scanned_wav_actually_loads_and_plays_through_sc_audio() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("audio");
    fs::create_dir_all(&music).unwrap();
    let wav_path = music.join("real_tone.wav");
    fs::write(&wav_path, common::wav_bytes(1.5)).unwrap();

    let imported = rig
        .local
        .import_paths(vec![wav_path.clone()])
        .await
        .unwrap();
    assert_eq!(imported.added_urns.len(), 1);
    let urn = &imported.added_urns[0];

    let resolved = rig
        .local
        .path(urn)
        .await
        .expect("LocalFiles must resolve scanned path");
    assert_eq!(resolved, wav_path);

    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    let loaded = engine
        .load(
            Input::Path(resolved),
            LoadOptions {
                start_paused: false,
                cache_key: Some(urn.clone()),
                crossfade: None,
            },
        )
        .await
        .expect("sc-audio must decode and play the scanned WAV");

    let secs = loaded
        .duration
        .expect("WAV duration must be reported by sc-audio");
    assert!((secs - 1.5).abs() < 0.05, "unexpected duration {secs}");
    rig.local.duration(urn, secs);
}
