use crate::common;

use std::fs;

use sc_app::{Body, Request};
use sc_local::{COVER_ROUTE, track_id_for_path};
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cover_route_serves_extracted_image_and_refuses_unknown_or_bad_paths() {
    let rig = common::build_rig(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();

    let png = common::minimal_png();
    let flac = music.join("covered.flac");
    fs::write(
        &flac,
        common::flac_bytes(44_100, 44_100, &[("TITLE", "Cover Test")], Some(&png)),
    )
    .unwrap();
    let plain = music.join("plain.wav");
    fs::write(&plain, common::wav_bytes(1.0)).unwrap();

    rig.local
        .import_paths(vec![flac.clone(), plain.clone()])
        .await
        .unwrap();
    let flac_id = track_id_for_path(&flac);
    let plain_id = track_id_for_path(&plain);

    let ok = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{flac_id}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(ok.status, 200);
    assert!(
        ok.headers
            .iter()
            .any(|(k, v)| k == "content-type" && v == "image/png")
    );
    assert!(
        ok.headers
            .iter()
            .any(|(k, v)| k == "x-content-type-options" && v == "nosniff")
    );
    match ok.body {
        Body::Bytes(bytes) => assert_eq!(bytes.as_ref(), png.as_slice()),
        Body::Stream(_) => panic!("expected bytes body"),
    }

    let no_cover = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{plain_id}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(no_cover.status, 404);

    let unknown = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: "deadbeef0123456789ab/cover".to_string(),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(unknown.status, 404);

    for bad in [
        "../secret/cover",
        "UPPERCASE/cover",
        "deadbeef/other",
        "deadbeef/cover/extra",
        "cover",
    ] {
        let resp = rig
            .app
            .serve(
                COVER_ROUTE,
                Request {
                    path: bad.to_string(),
                    ..Request::default()
                },
            )
            .await;
        assert_eq!(resp.status, 400, "path {bad} must be refused");
    }

    rig.app
        .dispatch("local.remove_tracks", json!({ "ids": [flac_id] }))
        .await
        .unwrap();
    let gone = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{flac_id}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(gone.status, 404);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cover_route_refuses_symlinks_and_windows_drive_prefix_names() {
    use std::os::unix::fs::symlink;

    use sc_local::{LEGACY_FILE, TRACK_FAMILY, covers_dir, local_urn};

    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let covers = covers_dir(&data_dir);
    fs::create_dir_all(&covers).unwrap();

    let secret = dir.path().join("secret.txt");
    fs::write(&secret, b"top-secret").unwrap();

    let id_sym = "0123456789abcdef0123";
    let id_drive = "fedcba9876543210fedc";
    symlink(&secret, covers.join(format!("{id_sym}.png"))).unwrap();

    let legacy = json!({
        "state": {
            "tracks": {
                id_sym: {
                    "id": id_sym,
                    "path": "/music/sym.flac",
                    "title": "Sym",
                    "cover": format!("{id_sym}.png"),
                    "bytes": 100,
                    "modifiedAt": 1,
                    "addedAt": 1
                },
                id_drive: {
                    "id": id_drive,
                    "path": "/music/drive.flac",
                    "title": "Drive",
                    "cover": "C:x.png",
                    "bytes": 100,
                    "modifiedAt": 1,
                    "addedAt": 1
                }
            },
            "order": [id_sym, id_drive],
            "folders": [],
            "excluded": [],
            "playlists": []
        },
        "version": 1
    });
    fs::write(
        data_dir.join(LEGACY_FILE),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();

    let rig = common::build_rig_in(dir, false, false);

    let sym_resp = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{id_sym}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(sym_resp.status, 404);

    let drive_slice = common::slice(&rig.app, &format!("{TRACK_FAMILY}{}", local_urn(id_drive)));
    assert!(drive_slice["track"]["artwork_url"].is_null());
    let drive_resp = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{id_drive}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(drive_resp.status, 404);
}
