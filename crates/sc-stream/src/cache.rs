use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use crate::part::PartFile;

const DATA_EXT: &str = ".dat";
const PART_EXT: &str = ".part";
const FNV1A_128_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV1A_128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

struct CacheEntry {
    path: PathBuf,
    size: u64,
    last_used: u64,
}

struct CacheIndex {
    entries: HashMap<String, CacheEntry>,
    total_bytes: u64,
    clock: u64,
}

pub struct DiskCache {
    dir: PathBuf,
    max_bytes: u64,
    part_seq: AtomicU64,
    index: Mutex<CacheIndex>,
}

impl DiskCache {
    pub fn open(dir: impl Into<PathBuf>, max_bytes: u64) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;

        let mut scanned = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.ends_with(PART_EXT) {
                if entry.metadata().is_ok_and(|m| m.is_file()) {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            let Some(encoded_key) = name.strip_suffix(DATA_EXT) else {
                continue;
            };
            let meta = entry.metadata()?;
            if !meta.is_file() {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            scanned.push((modified, encoded_key.to_owned(), path, meta.len()));
        }
        scanned.sort_by_key(|(mtime, _, _, _)| *mtime);

        let mut entries = HashMap::new();
        let mut total_bytes = 0u64;
        let mut clock = 0u64;
        for (_, encoded_key, path, size) in scanned {
            clock += 1;
            total_bytes = total_bytes.saturating_add(size);
            entries.insert(
                encoded_key,
                CacheEntry {
                    path,
                    size,
                    last_used: clock,
                },
            );
        }

        let cache = Self {
            dir,
            max_bytes,
            part_seq: AtomicU64::new(0),
            index: Mutex::new(CacheIndex {
                entries,
                total_bytes,
                clock,
            }),
        };
        cache.evict_locked(&mut cache.index.lock().unwrap(), None);
        Ok(cache)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn part_path(&self, key: &str) -> PathBuf {
        let seq = self.part_seq.fetch_add(1, Ordering::Relaxed);
        let encoded = encode_key(key);
        self.dir.join(format!("{encoded}.{seq}{PART_EXT}"))
    }

    pub fn get(&self, key: &str) -> Option<PathBuf> {
        let encoded = encode_key(key);
        let mut idx = self.index.lock().unwrap();
        let path = idx.entries.get(&encoded)?.path.clone();
        if !path.is_file() {
            if let Some(removed) = idx.entries.remove(&encoded) {
                idx.total_bytes = idx.total_bytes.saturating_sub(removed.size);
            }
            return None;
        }
        idx.clock += 1;
        let tick = idx.clock;
        if let Some(entry) = idx.entries.get_mut(&encoded) {
            entry.last_used = tick;
        }
        Some(path)
    }

    pub fn commit(&self, key: &str, part_path: &Path) -> io::Result<PathBuf> {
        let encoded = encode_key(key);
        let final_path = self.dir.join(format!("{encoded}{DATA_EXT}"));
        let size = fs::metadata(part_path)?.len();
        fs::rename(part_path, &final_path)?;

        let mut idx = self.index.lock().unwrap();
        if let Some(prev) = idx.entries.remove(&encoded) {
            idx.total_bytes = idx.total_bytes.saturating_sub(prev.size);
        }
        idx.clock += 1;
        let tick = idx.clock;
        idx.total_bytes = idx.total_bytes.saturating_add(size);
        idx.entries.insert(
            encoded.clone(),
            CacheEntry {
                path: final_path.clone(),
                size,
                last_used: tick,
            },
        );
        self.evict_locked(&mut idx, Some(&encoded));
        Ok(final_path)
    }

    pub fn commit_part(&self, key: &str, part: &PartFile) -> io::Result<PathBuf> {
        part.commit_with(|part_path| self.commit(key, part_path))
    }

    pub fn clear(&self) -> io::Result<()> {
        let paths: Vec<PathBuf> = {
            let mut idx = self.index.lock().unwrap();
            idx.total_bytes = 0;
            idx.entries.drain().map(|(_, entry)| entry.path).collect()
        };
        for path in paths {
            let _ = fs::remove_file(path);
        }
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.ends_with(DATA_EXT) && entry.metadata().is_ok_and(|m| m.is_file()) {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    pub fn total_bytes(&self) -> u64 {
        self.index.lock().unwrap().total_bytes
    }

    pub fn len(&self) -> usize {
        self.index.lock().unwrap().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, key: &str) -> bool {
        let encoded = encode_key(key);
        self.index.lock().unwrap().entries.contains_key(&encoded)
    }

    fn evict_locked(&self, idx: &mut CacheIndex, protect: Option<&str>) {
        while idx.total_bytes > self.max_bytes {
            let victim = idx
                .entries
                .iter()
                .filter(|(k, _)| Some(k.as_str()) != protect)
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(entry) = idx.entries.remove(&victim_key) {
                idx.total_bytes = idx.total_bytes.saturating_sub(entry.size);
                let _ = fs::remove_file(&entry.path);
            }
        }
    }
}

fn fnv1a_128(bytes: &[u8]) -> u128 {
    let mut hash = FNV1A_128_OFFSET;
    for &b in bytes {
        hash ^= u128::from(b);
        hash = hash.wrapping_mul(FNV1A_128_PRIME);
    }
    hash
}

fn encode_key(key: &str) -> String {
    let prefix: String = key
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
        .take(32)
        .map(char::from)
        .collect();
    let hash = fnv1a_128(key.as_bytes());
    if prefix.is_empty() {
        format!("k-{hash:032x}")
    } else {
        format!("{prefix}-{hash:032x}")
    }
}
