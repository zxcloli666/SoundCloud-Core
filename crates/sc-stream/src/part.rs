use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct PartFile {
    file: Mutex<Option<File>>,
    path: Mutex<PathBuf>,
    committed: AtomicBool,
}

impl PartFile {
    pub fn create_at(path: PathBuf) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)?;
        Ok(Self {
            file: Mutex::new(Some(file)),
            path: Mutex::new(path),
            committed: AtomicBool::new(false),
        })
    }

    pub fn create_temp(prefix: &str) -> io::Result<Self> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("sc-stream-{prefix}-{pid}-{seq}.part"));
        Self::create_at(path)
    }

    pub fn path(&self) -> PathBuf {
        self.path.lock().unwrap().clone()
    }

    pub fn close(&self) {
        let _ = self.file.lock().unwrap().take();
    }

    pub fn set_len(&self, len: u64) -> io::Result<()> {
        let mut guard = self.file.lock().unwrap();
        let file = guard
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "part file closed"))?;
        file.set_len(len)
    }

    pub fn write_at(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut guard = self.file.lock().unwrap();
        let file = guard
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "part file closed"))?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(data)?;
        file.flush()
    }

    pub fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let mut guard = self.file.lock().unwrap();
        if guard.is_none() && self.committed.load(Ordering::Acquire) {
            let path = self.path.lock().unwrap().clone();
            *guard = Some(File::open(path)?);
        }
        let file = guard
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "part file closed"))?;
        file.seek(SeekFrom::Start(offset))?;
        file.read(buf)
    }

    pub fn commit_with<F>(&self, commit_fn: F) -> io::Result<PathBuf>
    where
        F: FnOnce(&Path) -> io::Result<PathBuf>,
    {
        let mut guard = self.file.lock().unwrap();
        drop(guard.take());
        let part_path = self.path.lock().unwrap().clone();
        match commit_fn(&part_path) {
            Ok(final_path) => {
                *self.path.lock().unwrap() = final_path.clone();
                self.committed.store(true, Ordering::Release);
                *guard = Some(File::open(&final_path)?);
                Ok(final_path)
            }
            Err(err) => {
                *guard = File::open(&part_path).ok();
                Err(err)
            }
        }
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        self.close();
        if !self.committed.load(Ordering::Acquire) {
            let path = self.path.lock().unwrap();
            let _ = fs::remove_file(&*path);
        }
    }
}
