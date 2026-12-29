use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, mpsc};

use bytes::Bytes;
use futures_util::future::BoxFuture;
use sc_stream::{
    ByteStream, DiskCache, FetchedChunk, HlsConfig, HlsStream, SegmentFetcher, StreamError,
};

use crate::error::MobileError;

static STREAM_RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();

fn stream_runtime() -> Result<&'static tokio::runtime::Runtime, MobileError> {
    STREAM_RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("sc-mobile-stream")
                .enable_time()
                .build()
                .map_err(|err| err.to_string())
        })
        .as_ref()
        .map_err(|reason| MobileError::Internal {
            reason: reason.clone(),
        })
}

fn block_on_stream<F, T>(fut: F) -> Result<T, MobileError>
where
    F: Future<Output = Result<T, MobileError>> + Send + 'static,
    T: Send + 'static,
{
    let rt = stream_runtime()?;
    if tokio::runtime::Handle::try_current().is_ok() {
        let (tx, rx) = mpsc::sync_channel(1);
        rt.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv().map_err(|_| MobileError::Stream {
            reason: "stream runtime task dropped".into(),
        })?
    } else {
        rt.block_on(fut)
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileFetchResponse {
    pub status: u16,
    pub data: Vec<u8>,
    pub total_len: Option<u64>,
    pub content_range_start: Option<u64>,
}

#[uniffi::export(with_foreign)]
pub trait MobileSegmentFetcher: Send + Sync {
    fn fetch(
        &self,
        url: String,
        range_start: Option<u64>,
        range_end: Option<u64>,
    ) -> Result<MobileFetchResponse, MobileError>;
}

struct FetcherBridge(Arc<dyn MobileSegmentFetcher>);

impl SegmentFetcher for FetcherBridge {
    fn fetch(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> BoxFuture<'static, Result<FetchedChunk, StreamError>> {
        let fetcher = Arc::clone(&self.0);
        let url = url.to_owned();
        let (start, end) = match range {
            Some((s, e)) => (Some(s), e),
            None => (None, None),
        };
        Box::pin(async move {
            let res = tokio::task::spawn_blocking(move || fetcher.fetch(url, start, end))
                .await
                .map_err(|err| StreamError::Transport(err.to_string()))?
                .map_err(|err| StreamError::Transport(err.to_string()))?;
            Ok(FetchedChunk {
                data: Bytes::from(res.data),
                total_len: res.total_len,
                content_range_start: res.content_range_start,
                status: res.status,
            })
        })
    }
}

#[derive(uniffi::Object)]
pub struct MobileDiskCache {
    cache: Arc<DiskCache>,
}

#[uniffi::export]
impl MobileDiskCache {
    #[uniffi::constructor]
    pub fn open(dir: String, max_bytes: u64) -> Result<Self, MobileError> {
        let dir_path = PathBuf::from(dir);
        let cache = DiskCache::open(&dir_path, max_bytes).map_err(|err| MobileError::Io {
            reason: err.to_string(),
        })?;
        Ok(Self {
            cache: Arc::new(cache),
        })
    }

    pub fn cache_size_bytes(&self) -> u64 {
        self.cache.total_bytes()
    }

    pub fn cache_len(&self) -> u64 {
        self.cache.len() as u64
    }

    pub fn contains(&self, key: String) -> bool {
        self.cache.contains(&key)
    }

    pub fn get_path(&self, key: String) -> Option<String> {
        self.cache
            .get(&key)
            .map(|p| p.to_string_lossy().into_owned())
    }

    pub fn cache_clear(&self) -> Result<(), MobileError> {
        self.cache.clear().map_err(|err| MobileError::Io {
            reason: err.to_string(),
        })
    }

    pub fn prefetch_hls(
        &self,
        fetcher: Arc<dyn MobileSegmentFetcher>,
        playlist_url: String,
        cache_key: String,
        cenc_key: Option<Vec<u8>>,
    ) -> Result<String, MobileError> {
        let cenc_key = match cenc_key {
            Some(raw) => Some(raw.try_into().map_err(|_| MobileError::InvalidArg {
                reason: "CENC key must be 16 bytes".into(),
            })?),
            None => None,
        };
        if let Some(existing) = self.cache.get(&cache_key) {
            return Ok(existing.to_string_lossy().into_owned());
        }
        let cache = Arc::clone(&self.cache);
        let bridge: Arc<dyn SegmentFetcher> = Arc::new(FetcherBridge(fetcher));
        let cfg = HlsConfig {
            cenc_key,
            cache: Some((cache, cache_key)),
            ..HlsConfig::default()
        };
        block_on_stream(async move {
            let stream = HlsStream::open(bridge, &playlist_url, cfg)
                .await
                .map_err(|err| MobileError::Stream {
                    reason: err.to_string(),
                })?;
            let mut rx = stream.on_complete().ok_or_else(|| MobileError::Internal {
                reason: "missing completion channel".into(),
            })?;
            loop {
                if let Some(res) = rx.borrow().clone() {
                    return res
                        .map(|p| p.to_string_lossy().into_owned())
                        .map_err(|reason| MobileError::Stream { reason });
                }
                if rx.changed().await.is_err() {
                    return Err(MobileError::Stream {
                        reason: "stream aborted before completion".into(),
                    });
                }
            }
        })
    }
}
