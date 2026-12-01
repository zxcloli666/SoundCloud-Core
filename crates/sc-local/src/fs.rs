use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub trait LocalFile: Read + Seek + Send + Sync {
    fn byte_len(&self) -> Option<u64>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStat {
    pub is_dir: bool,
    pub is_file: bool,
    pub bytes: u64,
    pub modified_at: u64,
}

pub trait LocalFs: Send + Sync {
    fn stat(&self, path: &Path) -> io::Result<FileStat>;

    fn exists(&self, path: &Path) -> bool;

    fn read_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>>;

    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    fn read(&self, path: &Path) -> io::Result<Box<dyn LocalFile>>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StdFs;

struct StdFile {
    file: File,
    len: Option<u64>,
}

impl Read for StdFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl Seek for StdFile {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

impl LocalFile for StdFile {
    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

impl LocalFs for StdFs {
    fn stat(&self, path: &Path) -> io::Result<FileStat> {
        let meta = fs::metadata(path)?;
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        Ok(FileStat {
            is_dir: meta.is_dir(),
            is_file: meta.is_file(),
            bytes: meta.len(),
            modified_at,
        })
    }

    fn exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn read_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(dir)?.flatten() {
            out.push(entry.path());
        }
        Ok(out)
    }

    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    fn read(&self, path: &Path) -> io::Result<Box<dyn LocalFile>> {
        let file = File::open(path)?;
        let len = file.metadata().ok().map(|m| m.len());
        Ok(Box::new(StdFile { file, len }))
    }
}

pub(crate) fn path_key(path: &str) -> String {
    let mut normalized = String::with_capacity(path.len());
    let mut prev_slash = false;
    for ch in path.chars() {
        let ch = if ch == '\\' { '/' } else { ch };
        if ch == '/' {
            if !prev_slash {
                normalized.push('/');
            }
            prev_slash = true;
        } else {
            normalized.push(ch);
            prev_slash = false;
        }
    }
    if normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

pub(crate) fn under_folder(path: &str, folder: &str) -> bool {
    let folder_key = path_key(folder);
    if folder_key.is_empty() {
        return false;
    }
    let prefix = if folder_key == "/" {
        "/".to_string()
    } else {
        format!("{folder_key}/")
    };
    path_key(path).starts_with(&prefix)
}

pub(crate) fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

pub(crate) fn file_extension_upper(path: &str) -> String {
    let name = file_name_of(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_uppercase(),
        _ => String::new(),
    }
}
