use crate::common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use sc_app::Change;
use sc_local::{Deps, FileStat, IMPORT_KEY, LIBRARY_KEY, LocalFile, LocalFs, StdFs};
use serde_json::{Value, json};

struct PauseOn {
    target: usize,
    seen: AtomicUsize,
    inner: Mutex<PauseState>,
    cv: Condvar,
}

#[derive(Default)]
struct PauseState {
    paused: bool,
    released: bool,
}

impl PauseOn {
    fn new(target: usize) -> Self {
        Self {
            target,
            seen: AtomicUsize::new(0),
            inner: Mutex::new(PauseState::default()),
            cv: Condvar::new(),
        }
    }

    fn hit(&self) {
        if self.seen.fetch_add(1, Ordering::SeqCst) + 1 != self.target {
            return;
        }
        let mut state = self.inner.lock().unwrap();
        state.paused = true;
        self.cv.notify_all();
        while !state.released {
            state = self.cv.wait(state).unwrap();
        }
    }

    fn wait_paused(&self) {
        let mut state = self.inner.lock().unwrap();
        while !state.paused {
            state = self.cv.wait(state).unwrap();
        }
    }

    fn release(&self) {
        let mut state = self.inner.lock().unwrap();
        state.released = true;
        self.cv.notify_all();
    }
}

struct SteppingFs {
    gate: Arc<PauseOn>,
}

impl LocalFs for SteppingFs {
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
        self.gate.hit();
        StdFs.read(path)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn multi_file_scan_reports_done_and_total_progress_and_clears_when_finished() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let wav = common::wav_bytes(0.1);
    for i in 0..25 {
        fs::write(music.join(format!("track-{i:02}.wav")), &wav).unwrap();
    }

    let gate = Arc::new(PauseOn::new(21));
    let fs_mock = Arc::new(SteppingFs { gate: gate.clone() });
    let rig = common::build_rig_with_deps(
        dir,
        Deps {
            fs: fs_mock,
            check_on_start: false,
            ..Deps::default()
        },
        false,
    );

    let mut bus = rig.app.store().bus().subscribe();
    let local = rig.local.clone();
    let folder = music.clone();
    let scan_task = tokio::spawn(async move { local.import_paths(vec![folder]).await });

    let gate_wait = gate.clone();
    tokio::task::spawn_blocking(move || gate_wait.wait_paused())
        .await
        .unwrap();

    assert_eq!(
        common::slice(&rig.app, IMPORT_KEY)["scanning"],
        json!({ "done": 20, "total": 25 })
    );

    gate.release();
    let result = scan_task.await.unwrap().unwrap();
    assert_eq!(result.added_ids.len(), 25);
    assert_eq!(common::slice(&rig.app, LIBRARY_KEY)["count"], 25);
    assert_eq!(common::slice(&rig.app, IMPORT_KEY)["scanning"], Value::Null);

    let mut updates = Vec::new();
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && &*slice.key == IMPORT_KEY
        {
            updates.push(slice.value["scanning"].clone());
        }
    }
    assert!(updates.contains(&json!({ "done": 0, "total": 25 })));
    assert!(updates.contains(&json!({ "done": 20, "total": 25 })));
    assert!(updates.contains(&json!({ "done": 25, "total": 25 })));
    assert_eq!(updates.last(), Some(&Value::Null));
}
