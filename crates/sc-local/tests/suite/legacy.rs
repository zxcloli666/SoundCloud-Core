use crate::common;

use std::fs;

use sc_app::Request;
use sc_local::{
    COVER_ROUTE, LEGACY_FILE, LIBRARY_KEY, PLAYLIST_FAMILY, TRACK_FAMILY, covers_dir, local_urn,
    track_id_for_path,
};
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn legacy_zustand_store_imports_once_and_preserves_ids_and_playlists() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    let covers = covers_dir(&data_dir);
    fs::create_dir_all(&covers).unwrap();

    let music = dir.path().join("old-music");
    fs::create_dir_all(&music).unwrap();
    let track_a = music.join("a.wav");
    let track_b = music.join("b.wav");
    fs::write(&track_a, common::wav_bytes(1.0)).unwrap();
    fs::write(&track_b, common::wav_bytes(1.0)).unwrap();

    let id_a = track_id_for_path(&track_a);
    let id_b = track_id_for_path(&track_b);
    let png = common::minimal_png();
    fs::write(covers.join(format!("{id_a}.png")), &png).unwrap();

    let legacy = json!({
        "state": {
            "tracks": {
                id_a.clone(): {
                    "id": id_a,
                    "path": track_a.to_string_lossy(),
                    "title": "Old Song A",
                    "artist": "Old Artist",
                    "album": "Old Album",
                    "albumArtist": null,
                    "genre": "House",
                    "year": 2022,
                    "trackNumber": 2,
                    "durationMs": 120000,
                    "cover": format!("{id_a}.png"),
                    "bytes": 44144,
                    "modifiedAt": 1700000000000u64,
                    "addedAt": 1700000001000u64
                },
                id_b.clone(): {
                    "id": id_b,
                    "path": track_b.to_string_lossy(),
                    "title": "Old Song B",
                    "artist": null,
                    "album": null,
                    "albumArtist": null,
                    "genre": null,
                    "year": null,
                    "trackNumber": null,
                    "durationMs": 60000,
                    "cover": null,
                    "bytes": 44144,
                    "modifiedAt": 1700000000000u64,
                    "addedAt": 1700000002000u64
                }
            },
            "order": [id_a, id_b],
            "folders": [music.to_string_lossy()],
            "excluded": [],
            "playlists": [
                {
                    "id": "legacypl1",
                    "title": "Favorites",
                    "trackIds": [id_a, "dangling_id"],
                    "createdAt": 1700000003000u64
                }
            ]
        },
        "version": 1
    });
    fs::write(
        data_dir.join(LEGACY_FILE),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();

    let dir = {
        let rig = common::build_rig_in(dir, false, false);
        let lib = common::slice(&rig.app, LIBRARY_KEY);
        assert_eq!(lib["count"], 2);
        assert_eq!(lib["playlist_ids"], json!(["legacypl1"]));

        let urn_a = local_urn(&id_a);
        let slice_a = common::slice(&rig.app, &format!("{TRACK_FAMILY}{urn_a}"));
        assert_eq!(slice_a["track"]["title"], "Old Song A");
        assert_eq!(slice_a["track"]["user"]["username"], "Old Artist");

        let pl = common::slice(&rig.app, &format!("{PLAYLIST_FAMILY}legacypl1"));
        assert_eq!(pl["title"], "Favorites");
        assert_eq!(pl["track_ids"], json!([id_a]));
        assert_eq!(pl["track_urns"], json!([urn_a]));

        let resp = rig
            .app
            .serve(
                COVER_ROUTE,
                Request {
                    path: format!("{id_a}/cover"),
                    ..Request::default()
                },
            )
            .await;
        assert_eq!(resp.status, 200);

        rig.app
            .dispatch("local.remove_tracks", json!({ "ids": [id_b] }))
            .await
            .unwrap();
        rig.local.flush().await.unwrap();
        rig.dir
    };

    assert!(dir.path().join("data").join(LEGACY_FILE).exists());
    let restarted = common::build_rig_in(dir, false, false);
    assert_eq!(common::slice(&restarted.app, LIBRARY_KEY)["count"], 1);
    assert!(
        common::slice(
            &restarted.app,
            &format!("{TRACK_FAMILY}{}", local_urn(&id_b))
        )
        .is_null(),
        "second start must not re-import from legacy file"
    );
}
