mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use common::crypto::build_cenc_fmp4;
use common::{Route, TcpHttpFetcher, TestServer};
use sc_audio_diag::AudioStats;
use sc_stream::{ByteStream, HlsConfig, HlsStream};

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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hls_cenc_fmp4_rewrites_init_and_decrypts_segments() {
    let key = [0x9bu8; 16];
    let plain0 = b"cenc audio frame alpha 0123456789abcdef".to_vec();
    let plain1 = b"cenc audio frame beta  fedcba9876543210".to_vec();
    let (init, seg0) = build_cenc_fmp4(&key, &plain0, &[1, 2, 3, 4, 5, 6, 7, 8]);
    let (_, seg1) = build_cenc_fmp4(&key, &plain1, &[8, 7, 6, 5, 4, 3, 2, 1]);

    let m3u8 = "\
#EXTM3U
#EXT-X-MAP:URI=\"init.mp4\"
#EXTINF:5.0,
0.m4s
#EXTINF:5.0,
1.m4s
#EXT-X-ENDLIST
";

    let mut routes = HashMap::new();
    routes.insert(
        "/cenc.m3u8".into(),
        Route {
            body: m3u8.as_bytes().to_vec(),
            delay: Duration::ZERO,
        },
    );
    routes.insert(
        "/init.mp4".into(),
        Route {
            body: init,
            delay: Duration::ZERO,
        },
    );
    routes.insert(
        "/0.m4s".into(),
        Route {
            body: seg0,
            delay: Duration::ZERO,
        },
    );
    routes.insert(
        "/1.m4s".into(),
        Route {
            body: seg1,
            delay: Duration::ZERO,
        },
    );

    let server = TestServer::start(routes).await;
    let stats = Arc::new(AudioStats::new());

    let stream = Arc::new(
        HlsStream::open(
            Arc::new(TcpHttpFetcher),
            &server.url("/cenc.m3u8"),
            HlsConfig {
                cenc_key: Some(key),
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

    assert!(!got.windows(4).any(|w| w == b"enca" || w == b"sinf"));
    assert!(got.windows(4).any(|w| w == b"mp4a"));
    assert!(got.windows(plain0.len()).any(|w| w == plain0.as_slice()));
    assert!(got.windows(plain1.len()).any(|w| w == plain1.as_slice()));
    assert_eq!(stats.snapshot().cenc_segments_ok, 2);
}
