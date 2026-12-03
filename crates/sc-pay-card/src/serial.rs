use std::fs;
use std::io;
use std::path::PathBuf;

pub struct SerialStore {
    path: PathBuf,
}

impl SerialStore {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn highest(&self) -> i64 {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    }

    pub fn record(&self, serial: i64) -> io::Result<()> {
        if serial <= self.highest() {
            return Ok(());
        }
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let staging = self.path.with_extension("tmp");
        fs::write(&staging, serial.to_string())?;
        fs::rename(&staging, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;

    fn store(name: &str) -> (TempDir, SerialStore) {
        let dir = TempDir::new("boosty-card-serial", name);
        let path = dir.path().join("serial");
        (dir, SerialStore::at(path))
    }

    #[test]
    fn nothing_seen_yet_is_zero() {
        let (_dir, store) = store("empty");
        assert_eq!(store.highest(), 0);
    }

    #[test]
    fn the_highest_serial_is_kept_across_restarts() {
        let (_dir, first) = store("keep");
        first.record(10).unwrap();
        first.record(7).unwrap();
        let again = SerialStore::at(first.path.clone());
        assert_eq!(again.highest(), 10);
        again.record(12).unwrap();
        assert_eq!(first.highest(), 12);
    }

    #[test]
    fn a_damaged_file_reads_as_zero() {
        let (_dir, damaged) = store("damaged");
        fs::write(&damaged.path, "garbage").unwrap();
        assert_eq!(damaged.highest(), 0);
    }

    #[test]
    fn missing_parent_dir_is_created_on_record() {
        let root = TempDir::new("boosty-card-serial", "new");
        let dir = root.path().join("nested");
        let store = SerialStore::at(dir.join("serial"));
        store.record(42).unwrap();
        assert_eq!(store.highest(), 42);
    }
}
