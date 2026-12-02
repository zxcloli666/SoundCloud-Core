use std::path::{Path, PathBuf};

use sc_net::file_lru::mark_used;

use crate::audio::is_valid_file;
use crate::cache::Cache;
use crate::meta::{Metadata, meta_duration_ok, read_meta};
use crate::names::urn_to_filename;
use crate::types::TrackCacheEntry;

impl Cache {
    pub(crate) fn file_path(&self, urn: &str) -> PathBuf {
        self.roots.audio.join(urn_to_filename(urn))
    }

    pub(crate) fn liked_file_path(&self, urn: &str) -> PathBuf {
        self.roots.liked.join(urn_to_filename(urn))
    }

    pub(crate) fn incoming_file_path(&self, urn: &str) -> PathBuf {
        self.roots.incoming.join(urn_to_filename(urn))
    }

    pub(crate) fn is_clean_path(&self, path: &Path) -> bool {
        path.starts_with(&self.roots.audio) || path.starts_with(&self.roots.liked)
    }

    pub(crate) fn resolve_clean_path(&self, urn: &str) -> Option<PathBuf> {
        [self.liked_file_path(urn), self.file_path(urn)]
            .into_iter()
            .find(|path| is_valid_file(path))
    }

    pub(crate) fn resolve_path(&self, urn: &str) -> Option<PathBuf> {
        self.resolve_clean_path(urn).or_else(|| {
            let incoming = self.incoming_file_path(urn);
            is_valid_file(&incoming).then_some(incoming)
        })
    }

    pub fn hover_preload(&self) -> bool {
        self.prefs.borrow().hover_preload_on()
    }

    pub fn is_cached(&self, urn: &str) -> bool {
        self.resolve_path(urn).is_some()
    }

    pub fn get_cache_path(&self, urn: &str) -> Option<String> {
        self.resolve_path(urn)
            .map(|path| path.to_string_lossy().into_owned())
    }

    pub fn get_cache_entry(&self, urn: &str) -> Option<TrackCacheEntry> {
        let path = self.resolve_path(urn)?;
        let meta = read_meta(&path);
        if self.is_clean_path(&path) && !meta_duration_ok(meta.as_ref()) {
            tracing::warn!("[TrackCache] dropping truncated cache for {urn}");
            self.remove_cached(urn);
            return None;
        }
        Some(self.entry_at(&path, meta))
    }

    pub(crate) fn entry_at(&self, path: &Path, meta: Option<Metadata>) -> TrackCacheEntry {
        let pinned = self.is_pinned_path(path, meta.as_ref());
        TrackCacheEntry::of(path, meta.as_ref(), pinned)
    }

    fn is_pinned_path(&self, path: &Path, meta: Option<&Metadata>) -> bool {
        path.starts_with(&self.roots.liked) || meta.is_some_and(|meta| meta.liked)
    }

    pub fn is_pinned(&self, urn: &str) -> bool {
        self.resolve_path(urn)
            .is_some_and(|path| self.is_pinned_path(&path, read_meta(&path).as_ref()))
    }

    pub fn pinned_of(&self, urns: &[String]) -> Vec<String> {
        urns.iter()
            .filter(|urn| self.is_pinned(urn))
            .cloned()
            .collect()
    }

    pub fn mark_played(&self, urn: &str) {
        if let Some(path) = self.resolve_path(urn) {
            mark_used(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::MIN_AUDIO_SIZE;
    use crate::testing::fixture;

    #[tokio::test]
    async fn only_protected_files_count_as_pinned() {
        let rig = fixture("pinned");
        let cache = &rig.cache;
        let played = "soundcloud:tracks:40";
        let saved = "soundcloud:tracks:41";
        let missing = "soundcloud:tracks:42";
        std::fs::write(cache.file_path(played), vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
        std::fs::write(
            cache.liked_file_path(saved),
            vec![0u8; MIN_AUDIO_SIZE as usize],
        )
        .unwrap();

        assert!(!cache.get_cache_entry(played).unwrap().pinned);
        assert!(cache.get_cache_entry(saved).unwrap().pinned);
        assert!(!cache.is_pinned(played));
        assert!(cache.is_pinned(saved));
        assert!(!cache.is_pinned(missing));
        let asked = [played.to_string(), saved.to_string(), missing.to_string()];
        assert_eq!(cache.pinned_of(&asked), [saved]);
    }

    #[tokio::test]
    async fn a_clean_file_wins_over_the_raw_one_and_the_liked_dir_wins_over_audio() {
        let rig = fixture("resolve");
        let cache = &rig.cache;
        let urn = "soundcloud:tracks:9";
        let body = vec![0u8; MIN_AUDIO_SIZE as usize];
        std::fs::write(cache.incoming_file_path(urn), &body).unwrap();
        assert_eq!(cache.resolve_path(urn), Some(cache.incoming_file_path(urn)));
        std::fs::write(cache.file_path(urn), &body).unwrap();
        assert_eq!(cache.resolve_path(urn), Some(cache.file_path(urn)));
        std::fs::write(cache.liked_file_path(urn), &body).unwrap();
        assert_eq!(cache.resolve_path(urn), Some(cache.liked_file_path(urn)));
        assert!(cache.resolve_clean_path(urn).is_some());
    }
}
