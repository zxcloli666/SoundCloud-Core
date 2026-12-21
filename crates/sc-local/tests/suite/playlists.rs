use crate::common;

use std::fs;

use sc_local::{LIBRARY_KEY, PLAYLIST_FAMILY, VIEW_KEY, cover_url, local_urn, track_id_for_path};
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn playlists_crud_reorder_dedup_and_mosaic_covers() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();

    let png = common::minimal_png();
    let a = music.join("a.flac");
    let b = music.join("b.flac");
    let c = music.join("c.wav");
    fs::write(
        &a,
        common::flac_bytes(
            44_100,
            44_100,
            &[("TITLE", "Alpha"), ("ARTIST", "Zed")],
            Some(&png),
        ),
    )
    .unwrap();
    fs::write(
        &b,
        common::flac_bytes(
            44_100,
            88_200,
            &[("TITLE", "Beta"), ("ARTIST", "Amy")],
            Some(&png),
        ),
    )
    .unwrap();
    fs::write(&c, common::wav_bytes(3.0)).unwrap();

    rig.local
        .import_paths(vec![a.clone(), b.clone(), c.clone()])
        .await
        .unwrap();

    let id_a = track_id_for_path(&a);
    let id_b = track_id_for_path(&b);
    let id_c = track_id_for_path(&c);
    let urn_a = local_urn(&id_a);
    let urn_b = local_urn(&id_b);
    let urn_c = local_urn(&id_c);

    let err = rig
        .app
        .dispatch("local.playlist_create", json!({ "title": "   " }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid");

    let created = rig
        .app
        .dispatch(
            "local.playlist_create",
            json!({ "title": "Roadtrip", "track_ids": [urn_a, id_a, "nonexistent"] }),
        )
        .await
        .unwrap();
    let pl_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["title"], "Roadtrip");
    assert_eq!(created["track_ids"], json!([id_a]));
    assert_eq!(created["covers"], json!([cover_url(&id_a)]));

    let added = rig
        .app
        .dispatch(
            "local.playlist_add",
            json!({ "id": pl_id, "track_ids": [id_b, id_b, id_c, id_a] }),
        )
        .await
        .unwrap();
    assert_eq!(added["added"], 2);
    assert_eq!(added["already"], 1);
    assert_eq!(added["message"], "Added to Roadtrip");

    let again = rig
        .app
        .dispatch(
            "local.playlist_add",
            json!({ "id": pl_id, "track_ids": [id_a] }),
        )
        .await
        .unwrap();
    assert_eq!(again["added"], 0);
    assert_eq!(again["already"], 1);
    assert_eq!(again["message"], "Already in Roadtrip");

    rig.app
        .dispatch(
            "local.playlist_reorder",
            json!({ "id": pl_id, "track_ids": [id_c] }),
        )
        .await
        .unwrap();
    let pl = common::slice(&rig.app, &format!("{PLAYLIST_FAMILY}{pl_id}"));
    assert_eq!(pl["track_ids"], json!([id_c, id_a, id_b]));
    assert_eq!(pl["track_urns"], json!([urn_c, urn_a, urn_b]));
    assert_eq!(pl["covers"], json!([cover_url(&id_a), cover_url(&id_b)]));

    let pl_v = common::slice_version(&rig.app, &format!("{PLAYLIST_FAMILY}{pl_id}"));
    rig.app
        .dispatch(
            "local.playlist_rename",
            json!({ "id": pl_id, "title": "Roadtrip" }),
        )
        .await
        .unwrap();
    assert_eq!(
        common::slice_version(&rig.app, &format!("{PLAYLIST_FAMILY}{pl_id}")),
        pl_v
    );

    rig.app
        .dispatch(
            "local.playlist_rename",
            json!({ "id": pl_id, "title": "Night Drive" }),
        )
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, &format!("{PLAYLIST_FAMILY}{pl_id}"))["title"],
        "Night Drive"
    );

    rig.app
        .dispatch("local.open_playlist", json!({ "id": pl_id }))
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, VIEW_KEY)["playlist_id"], pl_id);
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_c, urn_a, urn_b])
    );

    rig.app
        .dispatch(
            "local.playlist_remove",
            json!({ "id": pl_id, "track_ids": [id_a] }),
        )
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_c, urn_b])
    );

    rig.app
        .dispatch("local.playlist_delete", json!({ "id": pl_id }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["playlist_id"],
        Value::Null
    );
    assert!(common::slice(&rig.app, &format!("{PLAYLIST_FAMILY}{pl_id}")).is_null());
    assert_eq!(
        common::slice(&rig.app, LIBRARY_KEY)["playlist_ids"],
        json!([])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn view_search_sort_filter_selection_and_noop_slice_stability() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();

    let a = music.join("a.flac");
    let b = music.join("b.flac");
    let c = music.join("c.wav");
    fs::write(
        &a,
        common::flac_bytes(
            44_100,
            44_100,
            &[
                ("TITLE", "Zebra"),
                ("ARTIST", "Beta Artist"),
                ("ALBUM", "Sky"),
            ],
            None,
        ),
    )
    .unwrap();
    fs::write(
        &b,
        common::flac_bytes(
            44_100,
            132_300,
            &[
                ("TITLE", "Apple"),
                ("ARTIST", "Alpha Artist"),
                ("ALBUM", "Ocean"),
            ],
            None,
        ),
    )
    .unwrap();
    fs::write(&c, common::wav_bytes(2.0)).unwrap();

    rig.local
        .import_paths(vec![a.clone(), b.clone(), c.clone()])
        .await
        .unwrap();
    let urn_a = local_urn(&track_id_for_path(&a));
    let urn_b = local_urn(&track_id_for_path(&b));
    let urn_c = local_urn(&track_id_for_path(&c));

    rig.app
        .dispatch("local.reorder", json!({ "ids": [urn_b] }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_b, urn_a, urn_c])
    );
    assert_eq!(common::slice(&rig.app, VIEW_KEY)["sortable"], true);

    rig.app
        .dispatch("local.set_sort", json!({ "sort": "title" }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_b, urn_c, urn_a])
    );
    assert_eq!(common::slice(&rig.app, VIEW_KEY)["sortable"], false);

    let v_same = common::slice_version(&rig.app, VIEW_KEY);
    rig.app
        .dispatch("local.set_sort", json!({ "sort": "title" }))
        .await
        .unwrap();
    assert_eq!(common::slice_version(&rig.app, VIEW_KEY), v_same);

    rig.app
        .dispatch("local.set_sort", json!({ "sort": "duration" }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_b, urn_c, urn_a])
    );

    rig.app
        .dispatch("local.set_sort", json!({ "sort": "artist" }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["items"],
        json!([urn_b, urn_a, urn_c])
    );

    rig.app
        .dispatch("local.set_selection", json!({ "ids": [urn_a, urn_b] }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["selected_urns"],
        json!([urn_a, urn_b])
    );

    rig.app
        .dispatch("local.set_query", json!({ "query": "ocean" }))
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, VIEW_KEY)["items"], json!([urn_b]));
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["selected_urns"],
        json!([urn_b])
    );

    rig.app
        .dispatch("local.toggle_selection", json!({ "id": urn_b }))
        .await
        .unwrap();
    assert_eq!(
        common::slice(&rig.app, VIEW_KEY)["selected_urns"],
        json!([])
    );

    let v_clear = common::slice_version(&rig.app, VIEW_KEY);
    rig.app
        .dispatch("local.clear_selection", Value::Null)
        .await
        .unwrap();
    assert_eq!(common::slice_version(&rig.app, VIEW_KEY), v_clear);
}
