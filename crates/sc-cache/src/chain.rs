use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_net::trace::{new_trace, within};
use tokio::sync::{Mutex as AsyncMutex, Notify};

use crate::cache::{ActiveDownload, Cache, CacheEvent};
use crate::ladder::Ladder;
use crate::meta::{Metadata, read_meta, write_meta};
use crate::progress::{Reporter, Tracking};
use crate::request::{Priority, Request};
use crate::types::TrackCacheEntry;

impl Cache {
    pub(crate) async fn ensure_cached(&self, req: Request) -> Result<TrackCacheEntry, String> {
        let cache = self.clone();
        tokio::spawn(async move { cache.traced_chain(req).await })
            .await
            .unwrap_or_else(|error| Err(format!("download task ended: {error}")))
    }

    async fn traced_chain(&self, req: Request) -> Result<TrackCacheEntry, String> {
        let trace = new_trace();
        let path = format!("/stream/{}", req.urn);
        let result = within(trace.clone(), self.cache_chain(req)).await;
        if let Err(message) = &result {
            tracing::warn!("[TrackCache] download chain failed: {message}");
            self.emit(CacheEvent::RequestFailed {
                service: "stream".to_string(),
                path,
                class: "download_chain".to_string(),
                message: message.clone(),
                trace,
            });
        }
        result
    }

    async fn cache_chain(&self, req: Request) -> Result<TrackCacheEntry, String> {
        let urn = req.urn.as_str();
        let expected = req.expected_duration_ms.filter(|&ms| ms > 0);
        self.stamp_expected_duration(urn, expected).await;
        if let Some(entry) = self.get_cache_entry(urn) {
            tracing::info!("[TrackCache] hit: {urn}");
            return Ok(entry);
        }
        if let Some(joined) = self.join_live_for_ensure(urn, expected).await {
            return joined;
        }
        let mut active = self.active.lock().await;
        if let Some(existing) = active.get(urn) {
            tracing::info!("[TrackCache] coalescing request for {urn}");
            if req.priority == Priority::Playback {
                existing.playback_joined.notify_one();
            }
            let notify = existing.notify.clone();
            let slot = existing.result.clone();
            drop(active);
            return self.join_download(urn, expected, notify, slot).await;
        }
        let notify = Arc::new(Notify::new());
        let slot = Arc::new(AsyncMutex::new(None));
        let playback_joined = Arc::new(Notify::new());
        active.insert(
            urn.to_string(),
            ActiveDownload {
                notify: notify.clone(),
                result: slot.clone(),
                playback_joined: playback_joined.clone(),
            },
        );
        drop(active);

        let reporter = Reporter::new(self.downloads.clone(), urn);
        let tracking = Tracking::begin(reporter.clone());
        let session = self.session_token();
        let session_id = session.as_deref();
        let downloaded = self
            .climb(Ladder {
                target_dir: &self.roots.incoming,
                reporter: &reporter,
                urls: &req.urls,
                download_urls: &req.download_urls,
                storage_urls: &req.storage_urls,
                session_id,
                wanted: self.allowed_quality(req.quality, session_id),
                stored: req.storage_quality,
                above: None,
                background: (req.priority != Priority::Playback)
                    .then_some(playback_joined.as_ref()),
                bulk: req.priority == Priority::Bulk,
            })
            .await;
        drop(tracking);

        if let Ok(path) = &downloaded {
            self.finalize_incoming(path, req.liked, expected).await;
            self.spawn_transcode(urn.to_string());
        }
        *slot.lock().await = Some(downloaded.clone());
        notify.notify_waiters();
        self.active.lock().await.remove(urn);
        downloaded.map(|path| self.current_entry(urn, path))
    }

    pub(crate) async fn join_download(
        &self,
        urn: &str,
        expected: Option<u64>,
        notify: Arc<Notify>,
        slot: Arc<AsyncMutex<Option<Result<PathBuf, String>>>>,
    ) -> Result<TrackCacheEntry, String> {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let mut result = slot.lock().await.clone();
        if result.is_none() {
            notified.await;
            result = slot.lock().await.clone();
        }
        match result {
            Some(Ok(path)) => {
                self.stamp_expected_duration(urn, expected).await;
                Ok(self.current_entry(urn, path))
            }
            Some(Err(error)) => Err(error),
            None => Err("download completed without result".into()),
        }
    }

    pub(crate) fn current_entry(&self, urn: &str, fallback: PathBuf) -> TrackCacheEntry {
        let current = self.resolve_path(urn).unwrap_or(fallback);
        self.entry_at(&current, read_meta(&current))
    }

    pub(crate) async fn finalize_incoming(
        &self,
        incoming_path: &Path,
        liked: bool,
        expected_duration_ms: Option<u64>,
    ) {
        if !incoming_path.starts_with(&self.roots.incoming) {
            return;
        }
        let mut meta =
            read_meta(incoming_path).unwrap_or_else(|| Metadata::bare(liked, expected_duration_ms));
        meta.liked |= liked;
        if expected_duration_ms.is_some() {
            meta.expected_duration_ms = expected_duration_ms;
        }
        write_meta(incoming_path, &meta).await;
        self.refresh_forge();
    }

    pub(crate) async fn stamp_expected_duration(&self, urn: &str, expected: Option<u64>) {
        let Some(expected) = expected else {
            return;
        };
        for path in [
            self.incoming_file_path(urn),
            self.liked_file_path(urn),
            self.file_path(urn),
        ] {
            if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
                continue;
            }
            let Some(mut meta) = read_meta(&path) else {
                continue;
            };
            if meta.expected_duration_ms.is_none_or(|ms| ms == 0) {
                meta.expected_duration_ms = Some(expected);
                write_meta(&path, &meta).await;
            }
            if meta.duration_ms.is_none() && self.is_clean_path(&path) {
                self.spawn_duration_probe(path);
            }
        }
    }
}

#[cfg(test)]
#[path = "chain_tests.rs"]
mod tests;
