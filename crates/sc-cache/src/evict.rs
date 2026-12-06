use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sc_net::file_lru::last_used;

use crate::cache::Cache;
use crate::meta::{read_meta, remove_meta};
use crate::names::{filename_to_urn, is_audio_cache_file};
use crate::sync::lock;

struct EvictableFile {
    path: PathBuf,
    urn: Option<String>,
    size: u64,
    last_used: SystemTime,
}

impl Cache {
    fn evictable_files(&self) -> Vec<EvictableFile> {
        let in_flight: HashSet<String> = lock(&self.transcoding).clone();
        let exporting = self.exporting_urns();
        let mut files = Vec::new();
        for dir in [&self.roots.audio, &self.roots.incoming] {
            let is_incoming = *dir == self.roots.incoming;
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_audio_cache_file(&path) {
                    continue;
                }
                let urn = filename_to_urn(&entry.file_name().to_string_lossy());
                if urn.as_ref().is_some_and(|urn| exporting.contains(urn)) {
                    continue;
                }
                if is_incoming {
                    if urn.as_ref().is_some_and(|urn| in_flight.contains(urn)) {
                        continue;
                    }
                    if read_meta(&path).is_some_and(|meta| meta.liked) {
                        continue;
                    }
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                files.push(EvictableFile {
                    path,
                    urn,
                    size: meta.len(),
                    last_used: last_used(&meta),
                });
            }
        }
        files
    }

    pub(crate) fn enforce_limit(&self, limit_mb: u64) {
        if limit_mb > 0 {
            self.enforce_limit_bytes(limit_mb * 1024 * 1024);
        }
    }

    pub(crate) fn enforce_limit_bytes(&self, limit_bytes: u64) {
        let mut files = self.evictable_files();
        let mut total: u64 = files.iter().map(|file| file.size).sum();
        if total <= limit_bytes {
            return;
        }
        let before = total;
        files.sort_by_key(|file| file.last_used);
        let mut removed = 0u32;
        for file in files {
            if total <= limit_bytes {
                break;
            }
            if remove_audio_file(&file.path) {
                total -= file.size;
                removed += 1;
            }
        }
        if removed > 0 {
            self.refresh_forge();
        }
        tracing::info!(
            "[TrackCache] evicted {removed} files, freed {} MB",
            (before - total) / (1024 * 1024)
        );
    }

    pub(crate) fn purge_played(&self, keep: Option<&str>) -> u32 {
        let removed = self
            .evictable_files()
            .into_iter()
            .filter(|file| keep.is_none() || file.urn.as_deref() != keep)
            .filter(|file| remove_audio_file(&file.path))
            .count() as u32;
        if removed > 0 {
            self.refresh_forge();
            tracing::info!("[TrackCache] cache off: removed {removed} played files");
        }
        removed
    }
}

fn remove_audio_file(path: &Path) -> bool {
    if std::fs::remove_file(path).is_err() {
        return false;
    }
    remove_meta(path);
    true
}

#[cfg(test)]
mod tests {
    use std::fs::FileTimes;
    use std::time::{Duration, SystemTime};

    use crate::audio::MIN_AUDIO_SIZE;
    use crate::testing::fixture;

    fn write_file(path: &std::path::Path) {
        std::fs::write(path, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
    }

    fn age(path: &std::path::Path, secs: u64) {
        let at = SystemTime::now() - Duration::from_secs(secs);
        let times = FileTimes::new().set_accessed(at).set_modified(at);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(times)
            .unwrap();
    }

    #[tokio::test]
    async fn limit_evicts_the_least_recently_played_track() {
        let rig = fixture("lru");
        let cache = &rig.cache;
        let replayed = "soundcloud:tracks:30";
        let forgotten = "soundcloud:tracks:31";
        write_file(&cache.file_path(replayed));
        write_file(&cache.file_path(forgotten));
        age(&cache.file_path(replayed), 600);
        age(&cache.file_path(forgotten), 300);

        cache.mark_played(replayed);
        cache.enforce_limit_bytes(MIN_AUDIO_SIZE);

        assert!(cache.file_path(replayed).exists());
        assert!(!cache.file_path(forgotten).exists());
    }

    #[tokio::test]
    async fn purge_keeps_the_current_track_and_protected_files() {
        let rig = fixture("purge");
        let cache = &rig.cache;
        let current = "soundcloud:tracks:10";
        let played = "soundcloud:tracks:11";
        let staged = "soundcloud:tracks:12";
        let liked = "soundcloud:tracks:13";
        let transcoding = "soundcloud:tracks:14";
        write_file(&cache.file_path(current));
        write_file(&cache.file_path(played));
        write_file(&cache.incoming_file_path(staged));
        write_file(&cache.liked_file_path(liked));
        write_file(&cache.incoming_file_path(transcoding));
        cache
            .transcoding
            .lock()
            .unwrap()
            .insert(transcoding.to_string());

        assert_eq!(cache.purge_played(Some(current)), 2);

        assert!(cache.file_path(current).exists());
        assert!(!cache.file_path(played).exists());
        assert!(!cache.incoming_file_path(staged).exists());
        assert!(cache.liked_file_path(liked).exists());
        assert!(cache.incoming_file_path(transcoding).exists());
    }

    #[tokio::test]
    async fn purge_spares_tracks_being_exported() {
        let rig = fixture("purge-export");
        let cache = &rig.cache;
        let exporting = "soundcloud:tracks:15";
        write_file(&cache.file_path(exporting));

        let guard = cache.hold_for_export(exporting);
        assert_eq!(cache.purge_played(None), 0);
        drop(guard);
        assert_eq!(cache.purge_played(None), 1);
    }

    #[tokio::test]
    async fn purge_without_a_current_track_clears_everything_unprotected() {
        let rig = fixture("purge-all");
        let cache = &rig.cache;
        let played = "soundcloud:tracks:20";
        let liked = "soundcloud:tracks:21";
        write_file(&cache.file_path(played));
        write_file(&cache.liked_file_path(liked));

        assert_eq!(cache.purge_played(None), 1);

        assert!(!cache.file_path(played).exists());
        assert!(cache.liked_file_path(liked).exists());
    }
}
