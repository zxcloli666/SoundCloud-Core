use crate::common;

use std::fs;

use sc_local::{
    IMPORT_KEY, LIBRARY_KEY, TRACK_FAMILY, VIEW_KEY, cover_url, covers_dir, local_urn,
    track_id_for_path,
};
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scan_reads_wav_and_flac_tags_covers_skips_and_failures() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(music.join("album")).unwrap();
    fs::create_dir_all(music.join(".secret")).unwrap();

    let wav_path = music.join("Morning Demo.wav");
    fs::write(&wav_path, common::wav_bytes(1.5)).unwrap();

    let png = common::minimal_png();
    let flac_path = music.join("album").join("midnight.flac");
    fs::write(
        &flac_path,
        common::flac_bytes(
            44_100,
            88_200,
            &[
                ("TITLE", "Midnight Sun"),
                ("ARTIST", "Nora"),
                ("ALBUM", "Northern Lights"),
                ("ALBUMARTIST", "Nora Collective"),
                ("GENRE", "Ambient"),
                ("DATE", "2024-05-10"),
                ("TRACKNUMBER", "3/10"),
            ],
            Some(&png),
        ),
    )
    .unwrap();

    fs::write(music.join("album").join("cover.jpg"), &png).unwrap();
    fs::write(
        music.join(".secret").join("hidden.wav"),
        common::wav_bytes(1.0),
    )
    .unwrap();
    fs::write(music.join("broken.mp3"), b"not real audio bytes").unwrap();

    rig.picker.answer([music.clone()]);
    let res = rig
        .app
        .dispatch("local.pick_folders", Value::Null)
        .await
        .unwrap();

    assert_eq!(res["outcome"], "added");
    assert_eq!(res["added_ids"].as_array().unwrap().len(), 2);
    assert!(
        res["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "cover.jpg" && s["reason"] == "unsupported")
    );
    assert!(
        res["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == ".secret" && s["reason"] == "hidden")
    );
    assert!(
        res["failed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["name"] == "broken.mp3" && f["reason"] == "corrupt")
    );

    let lib = common::slice(&rig.app, LIBRARY_KEY);
    assert_eq!(lib["count"], 2);
    assert_eq!(lib["playable_count"], 2);
    assert_eq!(lib["missing_count"], 0);
    assert_eq!(lib["folders"].as_array().unwrap().len(), 1);
    assert_eq!(lib["folders"][0]["label"], "music");
    assert_eq!(lib["folders"][0]["track_count"], 2);

    let flac_id = track_id_for_path(&flac_path);
    let flac_urn = local_urn(&flac_id);
    let flac_slice = common::slice(&rig.app, &format!("{TRACK_FAMILY}{flac_urn}"));
    assert_eq!(flac_slice["id"], flac_id);
    assert_eq!(flac_slice["urn"], flac_urn);
    assert_eq!(flac_slice["track"]["title"], "Midnight Sun");
    assert_eq!(flac_slice["track"]["user"]["username"], "Nora");
    assert_eq!(flac_slice["track"]["artwork_url"], cover_url(&flac_id));
    assert_eq!(flac_slice["track"]["genre"], "Ambient");
    assert_eq!(flac_slice["track"]["release_year"], 2024);
    assert_eq!(flac_slice["album"], "Northern Lights");
    assert_eq!(flac_slice["album_artist"], "Nora Collective");
    assert_eq!(flac_slice["track_number"], 3);
    assert_eq!(flac_slice["duration_ms"], 2000);
    assert_eq!(flac_slice["format"], "FLAC");
    assert_eq!(flac_slice["file_name"], "midnight.flac");
    assert_eq!(flac_slice["missing"], false);

    let wav_id = track_id_for_path(&wav_path);
    let wav_urn = local_urn(&wav_id);
    let wav_slice = common::slice(&rig.app, &format!("{TRACK_FAMILY}{wav_urn}"));
    assert_eq!(wav_slice["track"]["title"], "Morning Demo");
    assert_eq!(wav_slice["track"]["user"]["username"], "Unknown artist");
    assert_eq!(wav_slice["track"]["artwork_url"], Value::Null);
    assert_eq!(wav_slice["format"], "WAV");
    assert_eq!(wav_slice["duration_ms"], 1500);

    let serialized_all = format!(
        "{}{}{}{}",
        lib,
        common::slice(&rig.app, VIEW_KEY),
        common::slice(&rig.app, IMPORT_KEY),
        flac_slice
    );
    assert!(
        !serialized_all.contains(&music.to_string_lossy().into_owned()),
        "paths must never leak into slices"
    );

    rig.app
        .dispatch("local.reveal", json!({ "id": flac_urn }))
        .await
        .unwrap();
    assert_eq!(rig.opener.revealed(), vec![flac_path.clone()]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rescan_keeps_ids_does_not_bump_unchanged_slices_and_respects_exclusions() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let one = music.join("one.wav");
    let two = music.join("two.wav");
    fs::write(&one, common::wav_bytes(1.0)).unwrap();
    fs::write(&two, common::wav_bytes(1.0)).unwrap();

    let first = rig.local.import_paths(vec![music.clone()]).await.unwrap();
    assert_eq!(first.added_ids.len(), 2);
    let one_id = track_id_for_path(&one);
    let one_urn = local_urn(&one_id);
    let two_id = track_id_for_path(&two);

    let lib_v1 = common::slice_version(&rig.app, LIBRARY_KEY);
    let view_v1 = common::slice_version(&rig.app, VIEW_KEY);
    let track_v1 = common::slice_version(&rig.app, &format!("{TRACK_FAMILY}{one_urn}"));

    let rescan = rig.app.dispatch("local.rescan", Value::Null).await.unwrap();
    assert_eq!(rescan["outcome"], "nothing_new");
    assert_eq!(rescan["added_ids"].as_array().unwrap().len(), 0);
    assert_eq!(
        rescan["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["reason"] == "duplicate")
            .count(),
        2
    );
    assert_eq!(common::slice_version(&rig.app, LIBRARY_KEY), lib_v1);
    assert_eq!(common::slice_version(&rig.app, VIEW_KEY), view_v1);
    assert_eq!(
        common::slice_version(&rig.app, &format!("{TRACK_FAMILY}{one_urn}")),
        track_v1
    );

    rig.app
        .dispatch("local.remove_tracks", json!({ "ids": [one_id] }))
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 1);

    let after_remove = rig.app.dispatch("local.rescan", Value::Null).await.unwrap();
    assert_eq!(after_remove["outcome"], "nothing_new");
    assert!(
        after_remove["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "one.wav" && s["reason"] == "excluded")
    );
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 1);

    rig.picker.answer([one.clone()]);
    let explicit = rig
        .app
        .dispatch("local.pick_files", Value::Null)
        .await
        .unwrap();
    assert_eq!(explicit["outcome"], "added");
    assert_eq!(explicit["added_ids"], json!([one_id]));
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 2);

    let folder_id = common::slice(&rig.app, LIBRARY_KEY)["folders"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let removed = rig
        .app
        .dispatch("local.remove_folder", json!({ "id": folder_id }))
        .await
        .unwrap();
    assert_eq!(removed.as_array().unwrap().len(), 2);
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 0);
    assert!(common::slice(&rig.app, &format!("{TRACK_FAMILY}{}", local_urn(&two_id))).is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drop_hover_and_drop_paths_work_without_exposing_paths() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("drop");
    fs::create_dir_all(&music).unwrap();
    let wav = music.join("song.wav");
    fs::write(&wav, common::wav_bytes(1.0)).unwrap();
    let img = music.join("pic.png");
    fs::write(&img, common::minimal_png()).unwrap();

    rig.local.drop_enter(&[wav.clone(), img.clone()]);
    assert_eq!(common::slice(&rig.app, IMPORT_KEY)["dragging"], 1);

    let dropped = rig.local.drop_paths(vec![wav.clone(), img]).await.unwrap();
    assert_eq!(dropped.added_ids.len(), 1);
    assert_eq!(common::slice(&rig.app, IMPORT_KEY)["dragging"], Value::Null);
    assert_eq!(
        common::slice(&rig.app, IMPORT_KEY)["last"]["outcome"],
        "added"
    );

    rig.app
        .dispatch("local.clear_import", Value::Null)
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, IMPORT_KEY)["last"], Value::Null);
    assert!(!covers_dir(&rig.dir.path().join("data")).exists());
}
