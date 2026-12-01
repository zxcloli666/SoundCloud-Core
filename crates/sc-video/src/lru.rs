use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sc_net::file_lru::{CachedFile, collect_files, mark_used, trim_to_limit};
use tokio::runtime::Handle;

pub fn touch_async(runtime: &Handle, path: PathBuf) {
    runtime.spawn_blocking(move || mark_used(&path));
}

pub fn list_video_names(dir: &Path) -> HashSet<String> {
    videos(dir)
        .into_iter()
        .filter_map(|file| file.path.file_name()?.to_str().map(str::to_owned))
        .collect()
}

pub fn sweep_parts(dir: &Path) {
    for file in collect_files(&[dir]) {
        if !is_video(&file.path) {
            std::fs::remove_file(&file.path).ok();
        }
    }
}

pub fn size(dir: &Path) -> u64 {
    videos(dir).iter().map(|file| file.size).sum()
}

pub fn clear_except(dir: &Path, keep: &HashSet<String>) -> (u32, Vec<String>) {
    let mut removed = 0u32;
    let mut names = Vec::new();
    for file in collect_files(&[dir]) {
        let name = file.path.file_name().and_then(|n| n.to_str());
        if name.is_some_and(|n| keep.contains(n)) {
            continue;
        }
        let video = is_video(&file.path);
        if std::fs::remove_file(&file.path).is_ok() && video {
            removed += 1;
            if let Some(n) = name {
                names.push(n.to_owned());
            }
        }
    }
    (removed, names)
}

pub fn enforce_limit_bytes(dir: &Path, limit_bytes: u64, keep: Option<&str>) -> (u64, Vec<String>) {
    if limit_bytes == 0 {
        return (0, Vec::new());
    }
    let all = videos(dir);
    let total: u64 = all.iter().map(|f| f.size).sum();
    if total <= limit_bytes {
        return (0, Vec::new());
    }
    let (kept, evictable): (Vec<_>, Vec<_>) = all.into_iter().partition(|file| {
        keep.is_some_and(|name| file.path.file_name().is_some_and(|n| n == name))
    });
    let kept_bytes: u64 = kept.iter().map(|f| f.size).sum();
    let target = limit_bytes.saturating_sub(kept_bytes);
    let before: Vec<PathBuf> = evictable.iter().map(|f| f.path.clone()).collect();
    let freed = trim_to_limit(evictable, target);
    let removed = before
        .into_iter()
        .filter(|path| !path.exists())
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .collect();
    (freed, removed)
}

pub fn enforce_limit(dir: &Path, limit_mb: u64, keep: Option<&str>) -> (u64, Vec<String>) {
    enforce_limit_bytes(dir, limit_mb.saturating_mul(1024 * 1024), keep)
}

fn videos(dir: &Path) -> Vec<CachedFile> {
    collect_files(&[dir])
        .into_iter()
        .filter(|file| is_video(&file.path))
        .collect()
}

fn is_video(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "mp4")
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs::FileTimes;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn write_aged(path: &Path, size: usize, age_secs: u64) {
        std::fs::write(path, vec![0u8; size]).unwrap();
        let at = SystemTime::now() - Duration::from_secs(age_secs);
        let times = FileTimes::new().set_accessed(at).set_modified(at);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(times)
            .unwrap();
    }

    #[test]
    fn evicts_oldest_and_keeps_active_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_aged(&root.join("old.mp4"), 1000, 300);
        write_aged(&root.join("mid.mp4"), 1000, 200);
        write_aged(&root.join("new.mp4"), 1000, 100);

        let (freed, removed) = enforce_limit_bytes(root, 2000, Some("old.mp4"));
        assert_eq!(freed, 1000);
        assert_eq!(removed, vec!["mid.mp4".to_string()]);
        assert!(root.join("old.mp4").exists());
        assert!(!root.join("mid.mp4").exists());
        assert!(root.join("new.mp4").exists());
    }

    #[test]
    fn sweeps_parts_and_clears_except_live() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_aged(&root.join("done.mp4"), 10, 10);
        write_aged(&root.join("broken.part"), 40, 10);

        assert_eq!(size(root), 10);
        sweep_parts(root);
        assert!(!root.join("broken.part").exists());
        assert!(root.join("done.mp4").exists());

        write_aged(&root.join("live.part"), 20, 10);
        let keep = HashSet::from(["live.part".to_string()]);
        let (removed, names) = clear_except(root, &keep);
        assert_eq!(removed, 1);
        assert_eq!(names, vec!["done.mp4".to_string()]);
        assert_eq!(size(root), 0);
        assert!(root.join("live.part").exists());
    }
}
