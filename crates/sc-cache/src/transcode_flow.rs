use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::audio::{duration_ok, is_valid_file};
use crate::cache::Cache;
use crate::fsops::{dir_stats, list_incoming_urns};
use crate::meta::{Metadata, PlaybackQuality, meta_path, read_meta, write_meta};
use crate::names::urn_to_filename;
use crate::ports::Transcoder;
use crate::sync::lock;
use crate::types::{TranscodeStatus, TranscoderState};

const INCOMING_GRACE: Duration = Duration::from_secs(30);
const MAX_TRUNCATED_RETRIES: u8 = 2;

pub(crate) fn upgrades_existing(existing: &std::path::Path, incoming: PlaybackQuality) -> bool {
    let current = read_meta(existing)
        .map(|meta| meta.quality)
        .unwrap_or(PlaybackQuality::Sq);
    incoming.rank() > current.rank()
}

impl Cache {
    pub(crate) fn ready_transcoder(&self) -> Option<Arc<dyn Transcoder>> {
        let transcoder = self.transcoder.as_ref()?;
        (*transcoder.state().borrow() == TranscoderState::Ready).then(|| transcoder.clone())
    }

    pub fn transcode_status(&self) -> TranscodeStatus {
        let ffmpeg = self
            .transcoder
            .as_ref()
            .map(|transcoder| *transcoder.state().borrow())
            .unwrap_or(TranscoderState::Unavailable);
        let (incoming, incoming_bytes) = dir_stats(&self.roots.incoming);
        let (audio_count, audio_bytes) = dir_stats(&self.roots.audio);
        let (liked_count, liked_bytes) = dir_stats(&self.roots.liked);
        let mut transcoding_urns: Vec<String> = lock(&self.transcoding).iter().cloned().collect();
        transcoding_urns.sort();
        TranscodeStatus {
            ffmpeg,
            incoming,
            incoming_bytes,
            transcoding: transcoding_urns.len() as u32,
            transcoding_urns,
            clean: audio_count + liked_count,
            clean_bytes: audio_bytes + liked_bytes,
        }
    }

    pub async fn mp3_supported(&self) -> bool {
        let Some(transcoder) = self.ready_transcoder() else {
            return false;
        };
        *self
            .mp3_encoder
            .get_or_init(|| transcoder.mp3_supported())
            .await
    }

    pub(crate) fn spawn_duration_probe(&self, path: PathBuf) {
        let Some(transcoder) = self.ready_transcoder() else {
            return;
        };
        if !lock(&self.probing).insert(path.clone()) {
            return;
        }
        let cache = self.clone();
        tokio::spawn(async move {
            if let Some(duration_ms) = transcoder.probe_duration_ms(path.clone()).await
                && let Some(mut meta) = read_meta(&path)
            {
                meta.duration_ms = Some(duration_ms);
                write_meta(&path, &meta).await;
            }
            lock(&cache.probing).remove(&path);
        });
    }

    pub(crate) fn spawn_transcode(&self, urn: String) {
        let Some(transcoder) = self.ready_transcoder() else {
            return;
        };
        if !lock(&self.transcoding).insert(urn.clone()) {
            return;
        }
        self.refresh_forge();
        let cache = self.clone();
        tokio::spawn(async move {
            if let Err(error) = cache.run_transcode(transcoder.as_ref(), &urn).await {
                tracing::warn!("[TrackCache] transcode failed for {urn}: {error}");
            }
            lock(&cache.transcoding).remove(&urn);
            cache.refresh_forge();
        });
    }

    pub(crate) async fn run_transcode(
        &self,
        transcoder: &dyn Transcoder,
        urn: &str,
    ) -> Result<(), String> {
        let _permit = self
            .transcode_slots
            .acquire()
            .await
            .map_err(|error| error.to_string())?;
        let incoming = self.incoming_file_path(urn);
        if !is_valid_file(&incoming) {
            return Ok(());
        }
        let meta = read_meta(&incoming);
        let liked = meta.as_ref().is_some_and(|meta| meta.liked);
        let quality = meta
            .as_ref()
            .map(|meta| meta.quality)
            .unwrap_or(PlaybackQuality::Sq);
        let source = meta.as_ref().and_then(|meta| meta.source);
        let dest_dir = if liked {
            &self.roots.liked
        } else {
            &self.roots.audio
        };
        let clean_path = dest_dir.join(urn_to_filename(urn));
        if is_valid_file(&clean_path) && !upgrades_existing(&clean_path, quality) {
            self.schedule_remove_incoming(urn.to_string());
            return Ok(());
        }
        transcoder
            .to_m4a(incoming.clone(), clean_path.clone())
            .await?;
        let probed = transcoder.probe_duration_ms(clean_path.clone()).await;
        let latest = read_meta(&incoming);
        let liked = liked || latest.as_ref().is_some_and(|meta| meta.liked);
        let expected = latest.or(meta).and_then(|meta| meta.expected_duration_ms);

        let mut accepted_expected = expected;
        if let Some((actual, expected)) = probed.zip(expected)
            && !duration_ok(actual, expected)
        {
            let attempts = self.note_truncated(urn);
            if attempts <= MAX_TRUNCATED_RETRIES {
                tracing::warn!(
                    "[TrackCache] {urn} transcoded short ({actual}ms vs {expected}ms), discarding (attempt {attempts})"
                );
                tokio::fs::remove_file(&clean_path).await.ok();
                tokio::fs::remove_file(meta_path(&clean_path)).await.ok();
                self.remove_incoming(urn).await;
                return Ok(());
            }
            tracing::warn!(
                "[TrackCache] {urn}: only a {actual}ms preview is available, keeping it"
            );
            accepted_expected = probed;
        }
        self.clear_truncated(urn);

        let clean_meta = Metadata {
            quality,
            source,
            liked,
            expected_duration_ms: accepted_expected,
            duration_ms: probed,
        };
        write_meta(&clean_path, &clean_meta).await;
        if liked && !clean_path.starts_with(&self.roots.liked) {
            self.promote_to_liked(urn).await;
        }
        self.schedule_remove_incoming(urn.to_string());
        tracing::info!("[TrackCache] transcoded {urn} to {}", clean_path.display());
        Ok(())
    }

    pub(crate) async fn remove_incoming(&self, urn: &str) {
        let path = self.incoming_file_path(urn);
        tokio::fs::remove_file(&path).await.ok();
        tokio::fs::remove_file(meta_path(&path)).await.ok();
    }

    fn schedule_remove_incoming(&self, urn: String) {
        let cache = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(INCOMING_GRACE).await;
            let in_flight = lock(&cache.transcoding).contains(&urn);
            if !in_flight && cache.resolve_clean_path(&urn).is_some() {
                cache.remove_incoming(&urn).await;
                cache.refresh_forge();
            }
        });
    }

    fn note_truncated(&self, urn: &str) -> u8 {
        let mut map = lock(&self.truncated);
        let count = map.entry(urn.to_string()).or_insert(0);
        *count = count.saturating_add(1);
        *count
    }

    fn clear_truncated(&self, urn: &str) {
        lock(&self.truncated).remove(urn);
    }

    pub(crate) fn recover_incoming(&self) {
        if self.ready_transcoder().is_none() {
            return;
        }
        let urns = list_incoming_urns(&self.roots.incoming);
        if !urns.is_empty() {
            tracing::info!("[TrackCache] recovering {} incoming track(s)", urns.len());
        }
        for urn in urns {
            self.spawn_transcode(urn);
        }
    }
}
