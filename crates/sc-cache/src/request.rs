use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::types::TrackCacheEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Playback,
    Background,
    Bulk,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub urn: String,
    pub urls: Vec<String>,
    pub download_urls: Vec<String>,
    pub storage_urls: Vec<String>,
    pub quality: PlaybackQuality,
    pub storage_quality: PlaybackQuality,
    pub liked: bool,
    pub expected_duration_ms: Option<u64>,
    pub priority: Priority,
}

impl Request {
    pub fn bare(urn: &str) -> Self {
        Self {
            urn: urn.to_string(),
            urls: Vec::new(),
            download_urls: Vec::new(),
            storage_urls: Vec::new(),
            quality: PlaybackQuality::Sq,
            storage_quality: PlaybackQuality::Sq,
            liked: false,
            expected_duration_ms: None,
            priority: Priority::Playback,
        }
    }
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct Entry {
    pub urn: String,
    #[serde(flatten)]
    #[ts(flatten)]
    pub ask: Ask,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(rename_all = "snake_case")]
pub struct Ask {
    #[ts(type = "number | null")]
    #[serde(alias = "durationMs")]
    pub duration_ms: Option<u64>,
    #[serde(alias = "storageQuality")]
    pub storage_quality: Option<PlaybackQuality>,
    pub quality: Option<PlaybackQuality>,
}

impl Cache {
    pub fn request_for(&self, urn: &str, ask: &Ask, priority: Priority, liked: bool) -> Request {
        let premium = self.premium();
        let quality = ask
            .quality
            .unwrap_or_else(|| self.prefs.borrow().requested_quality(premium));
        Request {
            urn: urn.to_string(),
            urls: self.bases.stream_urls(urn, quality, premium),
            download_urls: self.bases.download_urls(urn, premium),
            storage_urls: self.bases.storage_urls(urn, premium),
            quality,
            storage_quality: ask.storage_quality.unwrap_or(PlaybackQuality::Sq),
            liked,
            expected_duration_ms: ask.duration_ms,
            priority,
        }
    }

    pub async fn ensure(
        &self,
        urn: &str,
        ask: &Ask,
        priority: Priority,
    ) -> Result<TrackCacheEntry, String> {
        self.ensure_cached(self.request_for(urn, ask, priority, false))
            .await
    }

    pub async fn upgrade(&self, urn: &str, ask: &Ask) -> bool {
        self.upgrade_cached(&self.request_for(urn, ask, Priority::Background, false))
            .await
    }

    pub fn preload(&self, entries: Vec<Entry>) {
        let mut queued = 0u32;
        for entry in entries {
            if self.is_cached(&entry.urn) {
                continue;
            }
            let Some(permit) = self.try_acquire_preload_slot() else {
                continue;
            };
            queued += 1;
            let request = self.request_for(&entry.urn, &entry.ask, Priority::Background, false);
            let cache = self.clone();
            let handle = tokio::spawn(async move {
                let _permit = permit;
                tracing::info!("[TrackCache] preloading {}", request.urn);
                let urn = request.urn.clone();
                if let Err(error) = cache.ensure_cached(request).await {
                    tracing::warn!("[TrackCache] preload {urn}: {error}");
                }
            })
            .abort_handle();
            if let Ok(mut preloads) = self.preloads.lock() {
                preloads.retain(|task| !task.is_finished());
                preloads.push(handle);
            }
        }
        if queued > 0 {
            tracing::info!("[TrackCache] queued {queued} preloads");
        }
    }
}
