use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::fs::{LocalFs, file_name_of, path_key};
use crate::types::{LocalFailReason, LocalImportFailure, LocalImportSkip, LocalSkipReason};

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "mp4", "aac", "flac", "ogg", "oga", "opus", "wav",
];

const LIST_EXTENSIONS: &[&str] = &["txt", "csv", "tsv", "m3u", "m3u8"];
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

pub(crate) const MAX_DEPTH: usize = 16;
pub(crate) const MAX_FILES: usize = 20_000;
pub(crate) const MAX_VISITED: usize = 50_000;
pub(crate) const MAX_DURATION: Duration = Duration::from_secs(60);
pub(crate) const SKIP_DETAIL_CAP: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanLimits {
    pub max_depth: usize,
    pub max_files: usize,
    pub max_visited: usize,
    pub max_duration: Duration,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_depth: MAX_DEPTH,
            max_files: MAX_FILES,
            max_visited: MAX_VISITED,
            max_duration: MAX_DURATION,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Collected {
    pub files: Vec<PathBuf>,
    pub folders: Vec<String>,
    pub explicit_paths: Vec<String>,
    pub skipped: Vec<LocalImportSkip>,
    pub skipped_total: usize,
    pub failed: Vec<LocalImportFailure>,
    pub failed_total: usize,
    pub visited: usize,
    pub limit_hit: bool,
}

impl Collected {
    pub(crate) fn note_skip(&mut self, path: &Path, reason: LocalSkipReason) {
        self.skipped_total += 1;
        if self.skipped.len() < SKIP_DETAIL_CAP {
            self.skipped.push(LocalImportSkip {
                name: display_name(path),
                reason,
            });
        }
    }

    pub(crate) fn note_fail(&mut self, path: &Path, reason: LocalFailReason) {
        self.failed_total += 1;
        if self.failed.len() < SKIP_DETAIL_CAP {
            self.failed.push(LocalImportFailure {
                name: display_name(path),
                reason,
            });
        }
    }

    fn hit_limit(&mut self, path: &Path) {
        if !self.limit_hit {
            self.limit_hit = true;
            self.note_skip(path, LocalSkipReason::Limit);
        }
    }
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

pub fn is_drop_candidate(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return true;
    };
    let lower = ext.to_ascii_lowercase();
    !LIST_EXTENSIONS.contains(&lower.as_str()) && !IMAGE_EXTENSIONS.contains(&lower.as_str())
}

pub fn track_id_for_path(path: &Path) -> String {
    let digest = Sha256::digest(path.to_string_lossy().as_bytes());
    hex::encode(&digest[..10])
}

pub fn folder_id_for_path(path: &str) -> String {
    let digest = Sha256::digest(path_key(path).as_bytes());
    hex::encode(&digest[..10])
}

pub(crate) fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

fn display_name(path: &Path) -> String {
    file_name_of(&path.to_string_lossy())
}

fn exhausted(out: &Collected, limits: ScanLimits, started: Instant) -> bool {
    out.limit_hit
        || out.files.len() >= limits.max_files
        || out.visited >= limits.max_visited
        || started.elapsed() >= limits.max_duration
}

fn walk(
    fs: &dyn LocalFs,
    dir: &Path,
    depth: usize,
    seen_dirs: &mut HashSet<PathBuf>,
    limits: ScanLimits,
    started: Instant,
    out: &mut Collected,
) {
    if depth > limits.max_depth {
        out.note_skip(dir, LocalSkipReason::Limit);
        return;
    }
    if exhausted(out, limits, started) {
        out.hit_limit(dir);
        return;
    }
    let Ok(mut paths) = fs.read_dir(dir) else {
        out.note_fail(dir, LocalFailReason::Unreadable);
        return;
    };
    paths.sort();
    for path in paths {
        if exhausted(out, limits, started) {
            out.hit_limit(&path);
            return;
        }
        out.visited += 1;
        if is_hidden(&path) {
            out.note_skip(&path, LocalSkipReason::Hidden);
            continue;
        }
        let Ok(stat) = fs.stat(&path) else {
            out.note_fail(&path, LocalFailReason::Unreadable);
            continue;
        };
        if stat.is_dir {
            let Ok(real) = fs.canonical(&path) else {
                out.note_fail(&path, LocalFailReason::Unreadable);
                continue;
            };
            if seen_dirs.insert(real) {
                walk(fs, &path, depth + 1, seen_dirs, limits, started, out);
            }
        } else if stat.is_file {
            if is_audio_file(&path) {
                out.files.push(path);
            } else {
                out.note_skip(&path, LocalSkipReason::Unsupported);
            }
        }
    }
}

pub(crate) fn collect(fs: &dyn LocalFs, roots: &[PathBuf], limits: ScanLimits) -> Collected {
    let mut seen_dirs = HashSet::new();
    let mut out = Collected::default();
    let started = Instant::now();

    for root in roots {
        if exhausted(&out, limits, started) {
            out.hit_limit(root);
            break;
        }
        out.visited += 1;
        let Ok(stat) = fs.stat(root) else {
            out.note_fail(root, LocalFailReason::Unreadable);
            continue;
        };
        if stat.is_dir {
            out.folders.push(root.to_string_lossy().into_owned());
            let real = match fs.canonical(root) {
                Ok(real) => real,
                Err(_) => {
                    out.note_fail(root, LocalFailReason::Unreadable);
                    continue;
                }
            };
            if seen_dirs.insert(real) {
                walk(fs, root, 0, &mut seen_dirs, limits, started, &mut out);
            }
        } else if stat.is_file {
            if is_audio_file(root) {
                out.explicit_paths.push(root.to_string_lossy().into_owned());
                out.files.push(root.clone());
            } else {
                out.note_skip(root, LocalSkipReason::Unsupported);
            }
        }
    }

    let mut unique = HashSet::new();
    out.files
        .retain(|p| unique.insert(path_key(&p.to_string_lossy())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::StdFs;

    #[test]
    fn track_id_matches_legacy_sha256_prefix() {
        let id = track_id_for_path(Path::new("/music/a.mp3"));
        assert_eq!(id, track_id_for_path(Path::new("/music/a.mp3")));
        assert_ne!(id, track_id_for_path(Path::new("/music/b.mp3")));
        assert_eq!(id.len(), 20);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn audio_extensions_are_case_insensitive() {
        assert!(is_audio_file(Path::new("a/B.MP3")));
        assert!(is_audio_file(Path::new("song.m4a")));
        assert!(is_audio_file(Path::new("song.FLAC")));
        assert!(is_audio_file(Path::new("song.wav")));
        assert!(!is_audio_file(Path::new("cover.jpg")));
        assert!(!is_audio_file(Path::new("noext")));
    }

    #[test]
    fn collect_records_skipped_hidden_and_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("album")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        for file in [
            "one.mp3",
            "album/two.flac",
            "album/cover.jpg",
            ".hidden/three.mp3",
        ] {
            std::fs::write(root.join(file), b"x").unwrap();
        }
        let collected = collect(
            &StdFs,
            &[root.to_path_buf(), root.join("one.mp3")],
            ScanLimits::default(),
        );
        assert_eq!(collected.files.len(), 2);
        assert!(
            collected
                .skipped
                .iter()
                .any(|s| s.name == "cover.jpg" && s.reason == LocalSkipReason::Unsupported)
        );
        assert!(
            collected
                .skipped
                .iter()
                .any(|s| s.name == ".hidden" && s.reason == LocalSkipReason::Hidden)
        );
    }
}
