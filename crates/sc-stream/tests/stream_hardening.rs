use std::fs;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind};
use sc_stream::{
    ByteStream, DiskCache, FetchedChunk, HlsConfig, HlsStream, RangeConfig, RangeStream,
    SegmentFetcher, StreamError,
};

struct FnFetcher<F>(F);

impl<F, Fut> SegmentFetcher for FnFetcher<F>
where
    F: Fn(String, Option<(u64, Option<u64>)>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<FetchedChunk, StreamError>> + Send + 'static,
{
    fn fetch(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> BoxFuture<'static, Result<FetchedChunk, StreamError>> {
        Box::pin((self.0)(url.to_owned(), range))
    }
}

#[tokio::test]
async fn http_404_status_chunk_is_rejected_without_caching() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = Arc::new(DiskCache::open(tmp.path(), 1024 * 1024).unwrap());
    let fetcher = Arc::new(FnFetcher(|_url, _range| async {
        Ok(FetchedChunk {
            data: Bytes::from_static(b"<html>404 Not Found</html>"),
            total_len: Some(26),
            content_range_start: Some(0),
            status: 404,
        })
    }));

    let hls_err = HlsStream::open(
        fetcher.clone(),
        "https://cdn.example/missing.m3u8",
        HlsConfig {
            cache: Some((Arc::clone(&cache), "k-hls".into())),
            ..HlsConfig::default()
        },
    )
    .await;
    assert!(matches!(
        hls_err,
        Err(StreamError::Http { status: 404, .. })
    ));

    let range_err = RangeStream::open(
        fetcher,
        "https://cdn.example/missing.mp3",
        RangeConfig {
            cache: Some((Arc::clone(&cache), "k-range".into())),
            ..RangeConfig::default()
        },
    )
    .await;
    assert!(matches!(
        range_err,
        Err(StreamError::Http { status: 404, .. })
    ));
    assert!(cache.is_empty());
}

#[tokio::test]
async fn range_open_rejects_206_without_total_len() {
    let fetcher = Arc::new(FnFetcher(|_url, _range| async {
        Ok(FetchedChunk::partial(Bytes::from(vec![1u8; 1024]), 0, None))
    }));
    let err = RangeStream::open(fetcher, "https://cdn.example/t.mp3", RangeConfig::default()).await;
    assert!(matches!(err, Err(StreamError::Transport(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_stream_handles_200_response_on_subsequent_range_request() {
    let payload: Vec<u8> = (0..8192u32)
        .map(|i| (i.wrapping_mul(17) & 0xff) as u8)
        .collect();
    let payload_bg = payload.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_bg = Arc::clone(&calls);

    let fetcher = Arc::new(FnFetcher(
        move |_url: String, range: Option<(u64, Option<u64>)>| {
            let data = payload_bg.clone();
            let n = calls_bg.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    let (_, Some(end)) = range.unwrap() else {
                        unreachable!();
                    };
                    let slice = Bytes::copy_from_slice(&data[..=(end as usize)]);
                    Ok(FetchedChunk::partial(slice, 0, Some(data.len() as u64)))
                } else {
                    Ok(FetchedChunk::full(Bytes::from(data)))
                }
            }
        },
    ));

    let stream = Arc::new(
        RangeStream::open(
            fetcher,
            "https://cdn.example/track.mp3",
            RangeConfig {
                chunk_size: 2048,
                ..RangeConfig::default()
            },
        )
        .await
        .unwrap(),
    );

    let mut rx = stream.on_complete().unwrap();
    while rx.borrow().is_none() {
        rx.changed().await.unwrap();
    }
    let path = rx.borrow().as_ref().unwrap().as_ref().unwrap().clone();
    assert_eq!(fs::read(path).unwrap(), payload);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hls_records_single_rebuffer_per_segment_wait() {
    let m3u8 = b"#EXTM3U\n#EXTINF:2.0,\ns0.ts\n#EXTINF:2.0,\ns1.ts\n#EXT-X-ENDLIST\n".to_vec();
    let s0 = vec![0xaa; 1024];
    let s1 = vec![0xbb; 1024];
    let (release_tx, release_rx) = tokio::sync::watch::channel(false);
    let fetcher = Arc::new(FnFetcher(
        move |url: String, _range: Option<(u64, Option<u64>)>| {
            let m3u8 = m3u8.clone();
            let s0 = s0.clone();
            let s1 = s1.clone();
            let mut release_rx = release_rx.clone();
            async move {
                if url.ends_with(".m3u8") {
                    Ok(FetchedChunk::full(Bytes::from(m3u8)))
                } else if url.ends_with("s0.ts") {
                    Ok(FetchedChunk::full(Bytes::from(s0)))
                } else {
                    let _ = release_rx.wait_for(|&go| go).await;
                    Ok(FetchedChunk::full(Bytes::from(s1)))
                }
            }
        },
    ));

    let stats = Arc::new(AudioStats::new());
    let trace = Arc::new(AudioTraceRing::default());
    let stream = Arc::new(
        HlsStream::open(
            fetcher,
            "https://cdn.example/p.m3u8",
            HlsConfig {
                stats: Some(Arc::clone(&stats)),
                trace: Some(Arc::clone(&trace)),
                ..HlsConfig::default()
            },
        )
        .await
        .unwrap(),
    );

    let reader: Arc<dyn ByteStream> = stream.clone();
    let read_task = tokio::task::spawn_blocking(move || {
        let cancel = AtomicBool::new(false);
        let mut out = Vec::new();
        let mut off = 0u64;
        let mut buf = [0u8; 1024];
        loop {
            let n = reader.read_at(off, &mut buf, &cancel).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            off += n as u64;
        }
        out
    });

    tokio::time::timeout(Duration::from_secs(5), async {
        while stats.snapshot().rebuffer_count == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("reader did not enter rebuffer wait");

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(stats.snapshot().rebuffer_count, 1);

    let _ = release_tx.send(true);
    let data = read_task.await.unwrap();

    assert_eq!(data.len(), 2048);
    assert_eq!(stats.snapshot().rebuffer_count, 1);
    let rebuf_events = trace
        .dump()
        .iter()
        .filter(|e| e.kind == TraceKind::Rebuffer)
        .count();
    assert_eq!(rebuf_events, 1);
}
