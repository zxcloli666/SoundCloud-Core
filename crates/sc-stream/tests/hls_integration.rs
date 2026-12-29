mod common;

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use common::crypto::encrypt_hls_aes128;
use common::{Route, TcpHttpFetcher, TestServer};
use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind};
use sc_stream::{ByteStream, DiskCache, HlsConfig, HlsStream};

fn read_all_blocking(stream: Arc<dyn ByteStream>) -> Vec<u8> {
    let cancel = AtomicBool::new(false);
    let mut out = Vec::new();
    let mut offset = 0u64;
    let mut buf = [0u8; 4096];
    loop {
        let n = stream.read_at(offset, &mut buf, &cancel).unwrap();
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        offset += n as u64;
    }
    out
}

fn route(body: Vec<u8>, delay: Duration) -> Route {
    Route { body, delay }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hls_progressive_init_segments_metrics_and_cache_commit() {
    let init = b"INIT_HDR".to_vec();
    let s0 = vec![0x11u8; 2048];
    let s1 = vec![0x22u8; 2048];
    let s2 = vec![0x33u8; 2048];
    let m3u8 = "\
#EXTM3U
#EXT-X-MEDIA-SEQUENCE:0
#EXT-X-MAP:URI=\"init.mp4\"
#EXTINF:4.0,
seg0.m4s
#EXTINF:4.0,
seg1.m4s
#EXTINF:2.5,
seg2.m4s
#EXT-X-ENDLIST
";

    let mut routes = HashMap::new();
    routes.insert(
        "/playlist.m3u8".into(),
        route(m3u8.as_bytes().to_vec(), Duration::ZERO),
    );
    routes.insert("/init.mp4".into(), route(init.clone(), Duration::ZERO));
    routes.insert("/seg0.m4s".into(), route(s0.clone(), Duration::ZERO));
    routes.insert(
        "/seg1.m4s".into(),
        route(s1.clone(), Duration::from_millis(20)),
    );
    routes.insert(
        "/seg2.m4s".into(),
        route(s2.clone(), Duration::from_millis(20)),
    );

    let server = TestServer::start(routes).await;
    let tmp = tempfile::tempdir().unwrap();
    let cache = Arc::new(DiskCache::open(tmp.path(), 1024 * 1024).unwrap());
    let stats = Arc::new(AudioStats::new());
    let trace = Arc::new(AudioTraceRing::default());

    let stream = Arc::new(
        HlsStream::open(
            Arc::new(TcpHttpFetcher),
            &server.url("/playlist.m3u8"),
            HlsConfig {
                prefetch_concurrency: 2,
                cenc_key: None,
                cache: Some((Arc::clone(&cache), "track-1".into())),
                stats: Some(Arc::clone(&stats)),
                trace: Some(Arc::clone(&trace)),
            },
        )
        .await
        .unwrap(),
    );

    assert_eq!(
        stream.expected_duration(),
        Some(Duration::from_millis(10_500))
    );

    let reader: Arc<dyn ByteStream> = stream.clone();
    let data = tokio::task::spawn_blocking(move || read_all_blocking(reader))
        .await
        .unwrap();

    let expected = [init, s0, s1, s2].concat();
    assert_eq!(data, expected);

    let mut rx = stream.on_complete().unwrap();
    while rx.borrow().is_none() {
        rx.changed().await.unwrap();
    }
    let committed = rx.borrow().as_ref().unwrap().as_ref().unwrap().clone();
    assert_eq!(fs::read(&committed).unwrap(), expected);
    assert_eq!(cache.get("track-1"), Some(committed));

    let entries = trace.dump();
    let seg_events = entries
        .iter()
        .filter(|e| e.kind == TraceKind::HlsSegment)
        .count();
    assert_eq!(seg_events, 3);
    assert!(stats.snapshot().ttfa_ms < 5_000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hls_aes128_encrypted_segments_decrypt_and_cache_key() {
    let key = [0x5au8; 16];
    let p0 = b"segment zero audio payload 000000".to_vec();
    let p1 = b"segment one audio payload 1111111".to_vec();
    let p2 = b"segment two audio payload 2222222".to_vec();

    let c0 = encrypt_hls_aes128(&p0, &key, &10u128.to_be_bytes());
    let c1 = encrypt_hls_aes128(&p1, &key, &11u128.to_be_bytes());
    let c2 = encrypt_hls_aes128(&p2, &key, &12u128.to_be_bytes());

    let m3u8 = "\
#EXTM3U
#EXT-X-MEDIA-SEQUENCE:10
#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"
#EXTINF:3.0,
s0.ts
#EXTINF:3.0,
s1.ts
#EXTINF:3.0,
s2.ts
#EXT-X-ENDLIST
";

    let mut routes = HashMap::new();
    routes.insert(
        "/enc.m3u8".into(),
        route(m3u8.as_bytes().to_vec(), Duration::ZERO),
    );
    routes.insert("/key.bin".into(), route(key.to_vec(), Duration::ZERO));
    routes.insert("/s0.ts".into(), route(c0, Duration::ZERO));
    routes.insert("/s1.ts".into(), route(c1, Duration::ZERO));
    routes.insert("/s2.ts".into(), route(c2, Duration::ZERO));

    let server = TestServer::start(routes).await;
    let stats = Arc::new(AudioStats::new());

    let stream = Arc::new(
        HlsStream::open(
            Arc::new(TcpHttpFetcher),
            &server.url("/enc.m3u8"),
            HlsConfig {
                stats: Some(Arc::clone(&stats)),
                ..HlsConfig::default()
            },
        )
        .await
        .unwrap(),
    );

    let reader: Arc<dyn ByteStream> = stream.clone();
    let got = tokio::task::spawn_blocking(move || read_all_blocking(reader))
        .await
        .unwrap();
    assert_eq!(got, [p0, p1, p2].concat());
    assert_eq!(stats.snapshot().cenc_segments_ok, 3);

    let key_hits = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|(path, _)| path == "/key.bin")
        .count();
    assert_eq!(key_hits, 1);
}
