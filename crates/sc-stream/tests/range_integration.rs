mod common;

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use common::{Route, TcpHttpFetcher, TestServer};
use sc_audio_diag::AudioStats;
use sc_stream::{ByteStream, DiskCache, RangeConfig, RangeStream};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_stream_206_priority_seek_and_disk_cache_lru() {
    let payload: Vec<u8> = (0..65_536u32)
        .map(|i| (i.wrapping_mul(31) & 0xff) as u8)
        .collect();
    let mut routes = HashMap::new();
    routes.insert(
        "/track.mp3".into(),
        Route {
            body: payload.clone(),
            delay: Duration::from_millis(15),
        },
    );
    let server = TestServer::start(routes).await;

    let tmp = tempfile::tempdir().unwrap();
    let cache = Arc::new(DiskCache::open(tmp.path(), 150_000).unwrap());
    let stats = Arc::new(AudioStats::new());

    let stream = Arc::new(
        RangeStream::open(
            Arc::new(TcpHttpFetcher),
            &server.url("/track.mp3"),
            RangeConfig {
                chunk_size: 4096,
                cache: Some((Arc::clone(&cache), "range-track".into())),
                stats: Some(Arc::clone(&stats)),
                trace: None,
            },
        )
        .await
        .unwrap(),
    );

    assert_eq!(stream.total_len(), Some(payload.len() as u64));
    assert!(stream.supports_range());

    let seek_offset = 45_000u64;
    let stream_seek = Arc::clone(&stream);
    let mid_slice = tokio::task::spawn_blocking(move || {
        let cancel = AtomicBool::new(false);
        let mut buf = vec![0u8; 512];
        let n = stream_seek.read_at(seek_offset, &mut buf, &cancel).unwrap();
        buf.truncate(n);
        buf
    })
    .await
    .unwrap();
    assert!(!mid_slice.is_empty());
    assert_eq!(
        mid_slice.as_slice(),
        &payload[seek_offset as usize..seek_offset as usize + mid_slice.len()]
    );
    let saw_seek_range = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|(path, hdr)| path == "/track.mp3" && hdr.as_deref() == Some("bytes=45000-49095"));
    assert!(
        saw_seek_range,
        "expected priority 206 fetch starting at seek offset"
    );

    let mut rx = stream.on_complete().unwrap();
    while rx.borrow().is_none() {
        rx.changed().await.unwrap();
    }
    let committed = rx.borrow().as_ref().unwrap().as_ref().unwrap().clone();
    assert_eq!(fs::read(&committed).unwrap(), payload);

    let p2 = cache.part_path("second");
    fs::write(&p2, vec![1u8; 60_000]).unwrap();
    cache.commit("second", &p2).unwrap();

    assert!(cache.get("range-track").is_some());

    let p3 = cache.part_path("third");
    fs::write(&p3, vec![2u8; 60_000]).unwrap();
    cache.commit("third", &p3).unwrap();

    assert!(cache.total_bytes() <= 150_000);
    assert!(cache.contains("range-track"));
    assert!(cache.contains("third"));
    assert!(!cache.contains("second"));
}
