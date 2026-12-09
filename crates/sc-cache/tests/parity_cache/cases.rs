use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_cache::{BULK_KEY, SAVED_KEY};
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};

use crate::rig::{RawReply, build, slice, start_raw, wait_slice};

const TRACK_SIZE: usize = 128 * 1024;
const SAMPLE_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xD9,
];

#[tokio::test]
async fn cover_save_downloads_image_bytes_to_disk() {
    let missing_hits = Arc::new(AtomicUsize::new(0));
    let good_hits = Arc::new(AtomicUsize::new(0));
    let missing_ref = missing_hits.clone();
    let good_ref = good_hits.clone();

    let missing_url = "https://i1.sndcdn.com/missing.jpg";
    let good_url = "https://i1.sndcdn.com/cover-good.jpg";
    let missing_b64 = "aHR0cHM6Ly9pMS5zbmRjZG4uY29tL21pc3NpbmcuanBn";
    let good_b64 = "aHR0cHM6Ly9pMS5zbmRjZG4uY29tL2NvdmVyLWdvb2QuanBn";

    let server = start_raw(move |_path, req| {
        if req.contains(good_b64) {
            good_ref.fetch_add(1, Ordering::SeqCst);
            RawReply {
                status: 200,
                content_type: "image/jpeg",
                extra_headers: Vec::new(),
                body: SAMPLE_JPEG.to_vec(),
                gate: None,
            }
        } else {
            if req.contains(missing_b64) {
                missing_ref.fetch_add(1, Ordering::SeqCst);
            }
            RawReply {
                status: 404,
                content_type: "application/json",
                extra_headers: Vec::new(),
                body: b"{}".to_vec(),
                gate: None,
            }
        }
    })
    .await;

    let harness = build(&server.base);
    let dest = harness.dir.path().join("saved-cover.jpg");

    harness
        .cache
        .save_cover(&[missing_url.to_string(), good_url.to_string()], &dest)
        .await
        .unwrap();

    assert_eq!(std::fs::read(&dest).unwrap(), SAMPLE_JPEG);
    assert_eq!(missing_hits.load(Ordering::SeqCst), 1);
    assert_eq!(good_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn clear_liked_cache_removes_pinned_tracks_and_keeps_evictable_audio() {
    let harness = build("http://127.0.0.1:1");

    let liked_a = harness.roots.liked.join("soundcloud_tracks_10.audio");
    let liked_b = harness.roots.liked.join("soundcloud_tracks_11.audio");
    let evictable = harness.roots.audio.join("soundcloud_tracks_20.audio");
    std::fs::write(&liked_a, vec![0xAAu8; TRACK_SIZE]).unwrap();
    std::fs::write(&liked_b, vec![0xBBu8; TRACK_SIZE]).unwrap();
    std::fs::write(&evictable, vec![0xCCu8; TRACK_SIZE]).unwrap();
    harness.cache.refresh_saved();

    assert_eq!(
        harness
            .app
            .dispatch("cache.liked_size", Value::Null)
            .await
            .unwrap(),
        json!((TRACK_SIZE * 2) as u64)
    );
    assert_eq!(
        slice(&harness.app, SAVED_KEY)["urns"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    harness
        .app
        .dispatch("cache.clear_liked", Value::Null)
        .await
        .unwrap();

    assert!(!liked_a.exists());
    assert!(!liked_b.exists());
    assert!(evictable.exists());
    assert_eq!(
        harness
            .app
            .dispatch("cache.liked_size", Value::Null)
            .await
            .unwrap(),
        json!(0)
    );
    assert_eq!(slice(&harness.app, SAVED_KEY), json!({ "urns": [] }));
    assert_eq!(
        harness
            .app
            .dispatch("cache.size", Value::Null)
            .await
            .unwrap(),
        json!(TRACK_SIZE as u64)
    );
}

#[tokio::test]
async fn cancelling_a_bulk_cache_run_stops_remaining_downloads_and_reports_cancelled() {
    let (release_tx, release_rx) = watch::channel(false);
    let arrived = Arc::new(Notify::new());
    let audio_hits = Arc::new(AtomicUsize::new(0));
    let arrived_ref = arrived.clone();
    let hits_ref = audio_hits.clone();

    let server = start_raw(move |raw_path, _req| {
        let path = raw_path.split('?').next().unwrap_or("");
        if path.starts_with("/tracks/") {
            RawReply {
                status: 302,
                content_type: "application/json",
                extra_headers: vec![("Location", "/audio.bin".to_string())],
                body: b"{}".to_vec(),
                gate: None,
            }
        } else if path == "/audio.bin" {
            hits_ref.fetch_add(1, Ordering::SeqCst);
            arrived_ref.notify_waiters();
            RawReply {
                status: 200,
                content_type: "audio/mpeg",
                extra_headers: vec![("x-audio-quality", "hq".to_string())],
                body: vec![0x55u8; TRACK_SIZE],
                gate: Some(release_rx.clone()),
            }
        } else {
            RawReply {
                status: 404,
                content_type: "application/json",
                extra_headers: Vec::new(),
                body: b"{}".to_vec(),
                gate: None,
            }
        }
    })
    .await;

    let harness = build(&server.base);
    let entries: Vec<Value> = (1..=10)
        .map(|id| json!({ "urn": format!("soundcloud:tracks:{id}") }))
        .collect();

    let wait_hit = arrived.notified();
    harness
        .app
        .dispatch(
            "cache.bulk_start",
            json!({ "scope": "likes", "entries": entries }),
        )
        .await
        .unwrap();

    wait_slice(&harness.app, BULK_KEY, |v| {
        v["active"].is_object() && v["active"]["scope"] == "likes"
    })
    .await;
    tokio::time::timeout(Duration::from_secs(10), wait_hit)
        .await
        .expect("bulk downloads never reached server");

    harness
        .app
        .dispatch("cache.bulk_cancel", Value::Null)
        .await
        .unwrap();
    let _ = release_tx.send(true);

    let finished = wait_slice(&harness.app, BULK_KEY, |v| {
        v["active"].is_null() && v["finished"].is_object()
    })
    .await;
    assert_eq!(finished["finished"]["phase"], "cancelled");
    assert_eq!(finished["finished"]["scope"], "likes");
    assert_eq!(finished["finished"]["total"], 10);
    assert!(
        audio_hits.load(Ordering::SeqCst) < 10,
        "cancelled bulk still downloaded all 10 tracks"
    );
}
