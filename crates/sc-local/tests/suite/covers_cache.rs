use crate::common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_local::{
    Deps, FileStat, LIBRARY_KEY, LocalFile, LocalFs, StdFs, covers_dir, track_id_for_path,
};
use serde_json::{Value, json};

#[derive(Default)]
struct CountingFs {
    reads: AtomicUsize,
}

impl LocalFs for CountingFs {
    fn stat(&self, path: &Path) -> io::Result<FileStat> {
        StdFs.stat(path)
    }

    fn exists(&self, path: &Path) -> bool {
        StdFs.exists(path)
    }

    fn read_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        StdFs.read_dir(dir)
    }

    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        StdFs.canonical(path)
    }

    fn read(&self, path: &Path) -> io::Result<Box<dyn LocalFile>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        StdFs.read(path)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn excluded_writes_no_cover_unchanged_rescan_skips_rewrite_and_case_dedups() {
    let fs_mock = Arc::new(CountingFs::default());
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let png = common::minimal_png();
    let flac = music.join("Song.flac");
    fs::write(
        &flac,
        common::flac_bytes(44_100, 44_100, &[("TITLE", "Song")], Some(&png)),
    )
    .unwrap();

    let rig = common::build_rig_with_deps(
        dir,
        Deps {
            fs: fs_mock.clone(),
            check_on_start: false,
            ..Deps::default()
        },
        false,
    );

    rig.local.import_paths(vec![music.clone()]).await.unwrap();
    let id = track_id_for_path(&flac);
    let cover_file = covers_dir(&rig.dir.path().join("data")).join(format!("{id}.png"));
    assert!(cover_file.is_file());
    let reads_after_first = fs_mock.reads.load(Ordering::SeqCst);

    rig.app.dispatch("local.rescan", Value::Null).await.unwrap();
    assert_eq!(
        fs_mock.reads.load(Ordering::SeqCst),
        reads_after_first,
        "unchanged rescan must not re-read tags or rewrite cover"
    );

    if cfg!(any(target_os = "macos", target_os = "windows")) {
        let alt_case = music.join("song.FLAC");
        let dup = rig.local.import_paths(vec![alt_case]).await.unwrap();
        assert_eq!(dup.added_ids.len(), 0);
        assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 1);
    }

    rig.app
        .dispatch("local.remove_tracks", json!({ "ids": [id] }))
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while cover_file.exists() && tokio::time::Instant::now() < deadline {
        tokio::task::yield_now().await;
    }
    assert!(!cover_file.exists());

    let rescan_excluded = rig.app.dispatch("local.rescan", Value::Null).await.unwrap();
    assert!(
        rescan_excluded["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["reason"] == "excluded")
    );
    assert!(
        !cover_file.exists(),
        "excluded file must never write a cover during rescan"
    );
}
