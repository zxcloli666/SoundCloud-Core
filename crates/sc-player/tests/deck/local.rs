use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use sc_model::Track;
use sc_player::LocalFiles;
use tempfile::TempDir;

use crate::rig::{Rig, rig, rig_with, shelf, track, until};
use crate::server::wav;

const URN: &str = "local:tracks:1";

#[derive(Default)]
struct Disk {
    files: HashMap<String, PathBuf>,
    missing: Mutex<Vec<String>>,
    durations: Mutex<Vec<(String, f64)>>,
}

impl LocalFiles for Disk {
    fn path(&self, urn: &str) -> Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>> {
        let path = self.files.get(urn).cloned();
        Box::pin(async move { path })
    }

    fn missing(&self, urn: &str) {
        self.missing.lock().unwrap().push(urn.to_string());
    }

    fn duration(&self, urn: &str, seconds: f64) {
        self.durations
            .lock()
            .unwrap()
            .push((urn.to_string(), seconds));
    }
}

fn local_track() -> Track {
    Track {
        urn: URN.to_string(),
        title: "home demo".to_string(),
        ..track(1, 2.0)
    }
}

async fn local_rig(file: &str, dir: &TempDir) -> (Rig, Arc<Disk>) {
    let disk = Arc::new(Disk {
        files: HashMap::from([(URN.to_string(), dir.path().join(file))]),
        ..Disk::default()
    });
    let rig = rig_with(shelf(&[]), Some(disk.clone())).await;
    (rig, disk)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_local_track_plays_the_file_the_port_names() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("demo.wav"), wav(2.0)).unwrap();
    let (rig, disk) = local_rig("demo.wav", &dir).await;
    rig.play(&[local_track()]);

    until("the local file plays", || {
        rig.deck()["file"] == URN && rig.deck()["loading"] == false
    })
    .await;
    assert!(rig.player.now().playing);
    assert_eq!(rig.deck()["copy"], false);
    let durations = disk.durations.lock().unwrap().clone();
    assert_eq!(durations.len(), 1);
    assert_eq!(durations[0].0, URN);
    assert!((durations[0].1 - 2.0).abs() < 0.1);
    assert!(rig.server.hits("POST", "/history").is_empty());
    assert!(!rig.cache.is_cached(URN));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_local_file_gone_from_the_disk_is_reported_and_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (rig, disk) = local_rig("gone.wav", &dir).await;
    let mut notices = rig.notices();
    rig.play(&[local_track()]);

    let notice = notices.next().await;
    assert_eq!(notice["kind"], "local_missing");
    assert_eq!(notice["urn"], URN);
    assert_eq!(notice["title"], "home demo");
    until("the player pauses", || !rig.player.now().playing).await;
    assert_eq!(*disk.missing.lock().unwrap(), [URN]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_the_port_a_local_track_fails_to_load() {
    let rig = rig(shelf(&[])).await;
    let mut notices = rig.notices();
    rig.play(&[local_track()]);

    let notice = notices.next().await;
    assert_eq!(notice["kind"], "load_error");
    assert!(notice["detail"].as_str().unwrap().contains("local files"));
    until("the player pauses", || !rig.player.now().playing).await;
}
