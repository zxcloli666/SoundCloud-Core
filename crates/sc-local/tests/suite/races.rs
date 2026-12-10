use crate::common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use sc_app::Request;
use sc_local::{
    COVER_ROUTE, Deps, FileStat, IMPORT_KEY, LIBRARY_KEY, LocalFile, LocalFs, StdFs, TRACK_FAMILY,
    local_urn, track_id_for_path,
};
use sc_player::LocalFiles;
use serde_json::{Value, json};

#[derive(Default)]
struct Gate {
    inner: Mutex<GateState>,
    cv: Condvar,
}

#[derive(Default)]
struct GateState {
    armed: bool,
    entered: bool,
    released: bool,
}

impl Gate {
    fn arm(&self) {
        let mut s = self.inner.lock().unwrap();
        s.armed = true;
        s.entered = false;
        s.released = false;
    }

    fn pause_if_armed(&self) {
        let mut s = self.inner.lock().unwrap();
        if !s.armed {
            return;
        }
        s.armed = false;
        s.entered = true;
        self.cv.notify_all();
        while !s.released {
            s = self.cv.wait(s).unwrap();
        }
    }

    fn wait_entered(&self) {
        let mut s = self.inner.lock().unwrap();
        while !s.entered {
            s = self.cv.wait(s).unwrap();
        }
    }

    fn release(&self) {
        let mut s = self.inner.lock().unwrap();
        s.released = true;
        self.cv.notify_all();
    }
}

#[derive(Default)]
struct GatedFs {
    read_gate: Arc<Gate>,
    exists_gate: Arc<Gate>,
    reads: AtomicUsize,
}

impl LocalFs for GatedFs {
    fn stat(&self, path: &Path) -> io::Result<FileStat> {
        StdFs.stat(path)
    }

    fn exists(&self, path: &Path) -> bool {
        self.exists_gate.pause_if_armed();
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
        self.read_gate.pause_if_armed();
        StdFs.read(path)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn drop_enter_racing_finished_scan_never_leaves_scanning_stuck() {
    let fs_mock = Arc::new(GatedFs::default());
    fs_mock.read_gate.arm();

    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let wav = music.join("race.wav");
    fs::write(&wav, common::wav_bytes(1.0)).unwrap();

    let rig = common::build_rig_with_deps(
        dir,
        Deps {
            fs: fs_mock.clone(),
            check_on_start: false,
            ..Deps::default()
        },
        false,
    );

    let local = rig.local.clone();
    let scan_path = wav.clone();
    let scan_task = tokio::spawn(async move { local.import_paths(vec![scan_path]).await });

    let gate = fs_mock.read_gate.clone();
    tokio::task::spawn_blocking(move || gate.wait_entered())
        .await
        .unwrap();

    assert!(common::slice(&rig.app, IMPORT_KEY)["scanning"].is_object());

    let local_drop = rig.local.clone();
    let drop_path = wav.clone();
    let dropper = tokio::spawn(async move {
        for _ in 0..64 {
            local_drop.drop_enter(std::slice::from_ref(&drop_path));
            tokio::task::yield_now().await;
            local_drop.drop_leave();
        }
    });

    fs_mock.read_gate.release();
    let res = scan_task.await.unwrap().unwrap();
    dropper.await.unwrap();

    assert_eq!(res.added_ids.len(), 1);
    let import = common::slice(&rig.app, IMPORT_KEY);
    assert_eq!(import["scanning"], Value::Null);
    assert_eq!(import["last"]["outcome"], "added");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_mark_set_during_check_missing_survives() {
    let fs_mock = Arc::new(GatedFs::default());
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let wav = music.join("alive.wav");
    fs::write(&wav, common::wav_bytes(1.0)).unwrap();

    let rig = common::build_rig_with_deps(
        dir,
        Deps {
            fs: fs_mock.clone(),
            check_on_start: false,
            ..Deps::default()
        },
        false,
    );

    rig.local.import_paths(vec![wav.clone()]).await.unwrap();
    let urn = local_urn(&track_id_for_path(&wav));

    fs_mock.exists_gate.arm();
    let local = rig.local.clone();
    let check_task = tokio::spawn(async move { local.check_missing().await });

    let gate = fs_mock.exists_gate.clone();
    tokio::task::spawn_blocking(move || gate.wait_entered())
        .await
        .unwrap();

    rig.local.missing(&urn);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{urn}"))["missing"],
        true
    );

    fs_mock.exists_gate.release();
    let gone = check_task.await.unwrap();

    assert_eq!(gone, vec![urn.clone()]);
    assert_eq!(
        common::slice(&rig.app, &format!("{TRACK_FAMILY}{urn}"))["missing"],
        true
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remove_folder_during_rescan_does_not_bring_tracks_back_and_reimport_keeps_cover() {
    let fs_mock = Arc::new(GatedFs::default());
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let png = common::minimal_png();
    let flac = music.join("cover.flac");
    fs::write(
        &flac,
        common::flac_bytes(44_100, 44_100, &[("TITLE", "Cover")], Some(&png)),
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
    let folder_id = common::slice(&rig.app, LIBRARY_KEY)["folders"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let extra = music.join("extra.flac");
    fs::write(
        &extra,
        common::flac_bytes(44_100, 44_100, &[("TITLE", "Extra")], Some(&png)),
    )
    .unwrap();

    fs_mock.read_gate.arm();
    let local = rig.local.clone();
    let rescan_task = tokio::spawn(async move { local.rescan().await });

    let gate = fs_mock.read_gate.clone();
    tokio::task::spawn_blocking(move || gate.wait_entered())
        .await
        .unwrap();

    rig.app
        .dispatch("local.remove_folder", json!({ "id": folder_id }))
        .await
        .unwrap();
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 0);

    fs_mock.read_gate.release();
    rescan_task.await.unwrap();
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 0);

    rig.local.import_paths(vec![flac.clone()]).await.unwrap();
    let flac_id = track_id_for_path(&flac);
    rig.app
        .dispatch("local.remove_tracks", json!({ "ids": [flac_id] }))
        .await
        .unwrap();
    rig.local.import_paths(vec![flac.clone()]).await.unwrap();

    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
    let resp = rig
        .app
        .serve(
            COVER_ROUTE,
            Request {
                path: format!("{flac_id}/cover"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(resp.status, 200);
}
