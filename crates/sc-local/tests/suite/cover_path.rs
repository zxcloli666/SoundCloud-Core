use crate::common;

use std::fs;

use sc_local::{covers_dir, local_urn, track_id_for_path};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cover_path_returns_only_safe_extracted_files() {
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

    let dir = fs::canonicalize(covers_dir(&rig.dir.path().join("data"))).unwrap();
    let path = rig.local.cover_path(&flac_id).unwrap();
    assert!(path.starts_with(&dir));
    assert_eq!(fs::read(&path).unwrap(), png);
    assert_eq!(
        rig.local.cover_path(&local_urn(&flac_id)),
        Some(path.clone())
    );

    assert_eq!(rig.local.cover_path(&plain_id), None);
    assert_eq!(rig.local.cover_path("0123456789abcdef"), None);
    assert_eq!(rig.local.cover_path("../etc"), None);

    #[cfg(unix)]
    {
        let outside = rig.dir.path().join("outside.png");
        fs::write(&outside, &png).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert_eq!(rig.local.cover_path(&flac_id), None);
    }
}
