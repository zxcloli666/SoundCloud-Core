use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sc_model::canonical_track_urn;

use crate::audio::{MIN_AUDIO_SIZE, is_valid_file};
use crate::meta::{meta_path, remove_meta};
use crate::names::{filename_to_urn, is_audio_cache_file, urn_to_filename};

pub(crate) fn dir_stats(dir: &Path) -> (u32, u64) {
    let mut count = 0u32;
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() && is_audio_cache_file(&entry.path()) {
            count += 1;
            total += meta.len();
        }
    }
    (count, total)
}

pub(crate) fn dir_size(dir: &Path) -> u64 {
    dir_stats(dir).1
}

pub(crate) fn clear_audio_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.metadata().is_ok_and(|meta| meta.is_file()) && is_audio_cache_file(&path) {
            std::fs::remove_file(&path).ok();
            remove_meta(&path);
        }
    }
}

pub(crate) fn collect_cached_urns(dir: &Path, seen: &mut HashSet<String>, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(urn) = filename_to_urn(&name.to_string_lossy()) else {
            continue;
        };
        if entry
            .metadata()
            .is_ok_and(|meta| meta.len() >= MIN_AUDIO_SIZE)
        {
            if seen.insert(urn.clone()) {
                out.push(urn);
            }
        } else {
            let path = entry.path();
            std::fs::remove_file(&path).ok();
            remove_meta(&path);
        }
    }
}

pub(crate) fn sweep_temp_files(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.contains(".part") || name.ends_with(".tmp") {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

pub(crate) fn rename_legacy_files(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(urn) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".audio"))
            .and_then(canonical_track_urn)
        else {
            continue;
        };
        let legacy = entry.path();
        let canonical = dir.join(urn_to_filename(&urn));
        if canonical.exists() {
            std::fs::remove_file(&legacy).ok();
            remove_meta(&legacy);
        } else if std::fs::rename(&legacy, &canonical).is_ok() {
            std::fs::rename(meta_path(&legacy), meta_path(&canonical)).ok();
        }
    }
}

pub(crate) fn list_incoming_urns(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !is_audio_cache_file(&path) {
            continue;
        }
        let Some(urn) = filename_to_urn(&entry.file_name().to_string_lossy()) else {
            continue;
        };
        if is_valid_file(&path) {
            out.push(urn);
        } else {
            std::fs::remove_file(&path).ok();
            remove_meta(&path);
        }
    }
    out
}

pub(crate) fn move_by_copy(from: &Path, to: &Path) -> bool {
    let temp = PathBuf::from(format!("{}.tmp", to.display()));
    let copied = std::fs::copy(from, &temp).is_ok()
        && std::fs::OpenOptions::new()
            .write(true)
            .open(&temp)
            .and_then(|file| file.sync_all())
            .is_ok()
        && std::fs::rename(&temp, to).is_ok();
    if !copied {
        std::fs::remove_file(&temp).ok();
        return false;
    }
    if std::fs::remove_file(from).is_err() {
        std::fs::remove_file(to).ok();
        return false;
    }
    true
}

pub(crate) fn temp_file_path(target_dir: &Path, urn: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    target_dir.join(format!("{}.{nonce}.part", urn_to_filename(urn)))
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(len: u64) -> Vec<u8> {
        vec![0u8; len as usize]
    }

    #[test]
    fn legacy_bare_id_files_move_to_canonical_names() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        std::fs::write(dir.join("42.audio"), b"legacy").unwrap();
        std::fs::write(meta_path(&dir.join("42.audio")), b"{}").unwrap();
        std::fs::write(dir.join("7.audio"), b"duplicate").unwrap();
        std::fs::write(dir.join("soundcloud_tracks_7.audio"), b"kept").unwrap();
        std::fs::write(dir.join("notes.audio"), b"other").unwrap();

        rename_legacy_files(dir);

        let renamed = dir.join("soundcloud_tracks_42.audio");
        assert_eq!(std::fs::read(&renamed).unwrap(), b"legacy");
        assert!(meta_path(&renamed).exists());
        assert!(!dir.join("42.audio").exists());
        assert_eq!(
            std::fs::read(dir.join("soundcloud_tracks_7.audio")).unwrap(),
            b"kept"
        );
        assert!(!dir.join("7.audio").exists());
        assert!(dir.join("notes.audio").exists());
    }

    #[test]
    fn move_by_copy_replaces_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from.audio");
        let to = dir.path().join("to.audio");
        std::fs::write(&from, b"audio").unwrap();

        assert!(move_by_copy(&from, &to));

        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"audio");
        assert!(!PathBuf::from(format!("{}.tmp", to.display())).exists());
    }

    #[test]
    fn a_sweep_drops_part_and_tmp_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        for name in [
            "soundcloud_tracks_1.audio.123.part",
            "soundcloud_tracks_1.audio.meta.json.tmp",
            "soundcloud_tracks_2.audio",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        sweep_temp_files(dir);
        let left: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["soundcloud_tracks_2.audio"]);
    }

    #[test]
    fn listing_urns_drops_undersized_stragglers() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        std::fs::write(dir.join("soundcloud_tracks_1.audio"), audio(MIN_AUDIO_SIZE)).unwrap();
        std::fs::write(dir.join("soundcloud_tracks_2.audio"), b"tiny").unwrap();
        std::fs::write(meta_path(&dir.join("soundcloud_tracks_2.audio")), b"{}").unwrap();

        assert_eq!(list_incoming_urns(dir), ["soundcloud:tracks:1"]);
        assert!(!dir.join("soundcloud_tracks_2.audio").exists());
        assert!(!meta_path(&dir.join("soundcloud_tracks_2.audio")).exists());
    }

    #[test]
    fn stats_count_audio_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        std::fs::write(dir.join("soundcloud_tracks_1.audio"), audio(10)).unwrap();
        std::fs::write(dir.join("soundcloud_tracks_1.audio.meta.json"), b"{}").unwrap();
        assert_eq!(dir_stats(dir), (1, 10));
        clear_audio_dir(dir);
        assert_eq!(dir_stats(dir), (0, 0));
        assert!(!dir.join("soundcloud_tracks_1.audio.meta.json").exists());
    }
}
