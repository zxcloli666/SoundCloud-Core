use std::collections::HashSet;
use std::time::UNIX_EPOCH;

use crate::audio::{MIN_AUDIO_SIZE, is_valid_file};
use crate::cache::Cache;
use crate::fsops::{clear_audio_dir, collect_cached_urns, dir_size, move_by_copy};
use crate::meta::{meta_path, read_meta, remove_meta, write_meta_sync};
use crate::names::{filename_to_urn, is_audio_cache_file};
use crate::request::Request;
use crate::types::{CacheInventoryEntry, Stage, TrackCacheEntry};

impl Cache {
    pub(crate) fn cache_size(&self) -> u64 {
        dir_size(&self.roots.audio) + dir_size(&self.roots.incoming)
    }

    pub(crate) fn liked_cache_size(&self) -> u64 {
        dir_size(&self.roots.liked)
    }

    pub(crate) fn liked_has_file(&self, urn: &str) -> bool {
        std::fs::metadata(self.liked_file_path(urn)).is_ok_and(|meta| meta.len() >= MIN_AUDIO_SIZE)
    }

    pub(crate) async fn promote_to_liked(&self, urn: &str) -> bool {
        if self.liked_has_file(urn) {
            return true;
        }
        let audio = self.file_path(urn);
        let big_enough = std::fs::metadata(&audio).is_ok_and(|meta| meta.len() >= MIN_AUDIO_SIZE);
        if !big_enough {
            return false;
        }
        let liked = self.liked_file_path(urn);
        let audio_meta = meta_path(&audio);
        let liked_meta = meta_path(&liked);
        if tokio::fs::rename(&audio, &liked).await.is_ok() {
            tokio::fs::rename(&audio_meta, &liked_meta).await.ok();
            self.refresh_saved();
            return true;
        }
        let Ok(bytes) = tokio::fs::read(&audio).await else {
            return false;
        };
        if tokio::fs::write(&liked, &bytes).await.is_err() {
            return false;
        }
        if let Ok(meta_bytes) = tokio::fs::read(&audio_meta).await {
            tokio::fs::write(&liked_meta, &meta_bytes).await.ok();
            tokio::fs::remove_file(&audio_meta).await.ok();
        }
        tokio::fs::remove_file(&audio).await.ok();
        self.refresh_saved();
        true
    }

    pub(crate) fn demote_from_liked(&self, urn: &str) -> bool {
        let staged = self.incoming_file_path(urn);
        if let Some(mut meta) = read_meta(&staged).filter(|meta| meta.liked) {
            meta.liked = false;
            write_meta_sync(&staged, &meta);
        }
        let liked = self.liked_file_path(urn);
        if !is_valid_file(&liked) {
            self.refresh_saved();
            return false;
        }
        let audio = self.file_path(urn);
        let meta = read_meta(&liked);
        let moved = if is_valid_file(&audio) {
            std::fs::remove_file(&liked).is_ok()
        } else {
            std::fs::rename(&liked, &audio).is_ok() || move_by_copy(&liked, &audio)
        };
        if !moved {
            return false;
        }
        if let Some(mut meta) = meta {
            meta.liked = false;
            write_meta_sync(&audio, &meta);
        }
        remove_meta(&liked);
        self.refresh_saved();
        true
    }

    pub async fn save_offline(
        &self,
        req: Request,
        refetch: bool,
    ) -> Result<TrackCacheEntry, String> {
        let urn = req.urn.clone();
        if refetch {
            self.remove_cached(&urn);
            if self.is_cached(&urn) {
                return Err("cached file is in use".into());
            }
        } else {
            self.pin_existing(&urn).await;
        }
        let entry = self.ensure_cached(Request { liked: true, ..req }).await?;
        self.pin_existing(&urn).await;
        self.offline.remember_pinned(&urn);
        self.refresh_saved();
        Ok(self
            .resolve_path(&urn)
            .map(|path| self.entry_at(&path, read_meta(&path)))
            .unwrap_or(entry))
    }

    pub(crate) async fn pin_existing(&self, urn: &str) {
        let incoming = self.incoming_file_path(urn);
        if is_valid_file(&incoming) {
            self.finalize_incoming(&incoming, true, None).await;
        }
        self.promote_to_liked(urn).await;
    }

    pub fn clear_cache(&self) {
        clear_audio_dir(&self.roots.audio);
        clear_audio_dir(&self.roots.incoming);
        self.refresh_saved();
    }

    pub fn clear_liked_cache(&self) {
        clear_audio_dir(&self.roots.liked);
        self.offline.forget_all_pinned();
        self.refresh_saved();
    }

    pub fn remove_collection_and_orphans(&self, scope: &str) -> usize {
        let orphans = self.offline.forget_collection(scope);
        let mut removed = 0usize;
        for urn in orphans {
            if self.remove_cached(&urn) {
                removed += 1;
            }
        }
        removed
    }

    pub fn remove_cached(&self, urn: &str) -> bool {
        let mut removed = false;
        for path in [
            self.liked_file_path(urn),
            self.file_path(urn),
            self.incoming_file_path(urn),
        ] {
            if std::fs::metadata(&path).is_ok() {
                removed |= std::fs::remove_file(&path).is_ok();
                remove_meta(&path);
            }
        }
        self.offline.forget_pinned(urn);
        self.refresh_saved();
        removed
    }

    pub(crate) fn list_cached_urns(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut urns = Vec::new();
        for dir in [&self.roots.liked, &self.roots.audio, &self.roots.incoming] {
            collect_cached_urns(dir, &mut seen, &mut urns);
        }
        urns
    }

    pub fn cache_inventory(&self) -> Vec<CacheInventoryEntry> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (dir, stage, in_liked_dir) in [
            (&self.roots.liked, Stage::Clean, true),
            (&self.roots.audio, Stage::Clean, false),
            (&self.roots.incoming, Stage::Raw, false),
        ] {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_audio_cache_file(&path) {
                    continue;
                }
                let Some(urn) = filename_to_urn(&entry.file_name().to_string_lossy()) else {
                    continue;
                };
                let Ok(fs_meta) = entry.metadata() else {
                    continue;
                };
                if !fs_meta.is_file() || fs_meta.len() < MIN_AUDIO_SIZE {
                    continue;
                }
                if !seen.insert(urn.clone()) {
                    continue;
                }
                let modified_at = fs_meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|since| since.as_secs());
                let meta = read_meta(&path);
                out.push(CacheInventoryEntry {
                    urn,
                    bytes: fs_meta.len(),
                    stage,
                    liked: in_liked_dir || meta.as_ref().is_some_and(|meta| meta.liked),
                    quality: meta.as_ref().map(|meta| meta.quality),
                    source: meta.as_ref().and_then(|meta| meta.source),
                    duration_ms: meta.as_ref().and_then(|meta| meta.duration_ms),
                    expected_duration_ms: meta.as_ref().and_then(|meta| meta.expected_duration_ms),
                    modified_at,
                });
            }
        }
        out
    }
}
