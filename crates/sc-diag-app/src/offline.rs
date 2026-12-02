use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use chrono::Local;

use crate::fs::temp_sibling;

pub fn write(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let stem = format!("scd-diagnostics-{}", Local::now().format("%Y%m%d-%H%M%S"));
    let tmp = temp_sibling(&dir.join(format!("{stem}.json")));
    if let Err(error) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(error.to_string());
    }
    let result = place_unique(dir, &stem, &tmp, bytes);
    let _ = fs::remove_file(&tmp);
    result
}

fn place_unique(dir: &Path, stem: &str, tmp: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    for suffix in 1u32..=10_000 {
        let name = if suffix == 1 {
            format!("{stem}.json")
        } else {
            format!("{stem}-{suffix}.json")
        };
        let path = dir.join(name);
        match fs::hard_link(tmp, &path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    file.write_all(bytes).map_err(|error| error.to_string())?;
                    return Ok(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.to_string()),
            },
        }
    }
    Err("too many diagnostics files in the same second".to_string())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn writes_timestamped_files_without_clobbering_in_same_second() {
        let dir = TempDir::new().unwrap();
        let first = write(dir.path(), b"{\"a\":1}").unwrap();
        let second = write(dir.path(), b"{\"a\":2}").unwrap();
        assert_ne!(first, second);
        let first_name = first.file_name().unwrap().to_string_lossy();
        let second_name = second.file_name().unwrap().to_string_lossy();
        assert!(first_name.starts_with("scd-diagnostics-") && first_name.ends_with(".json"));
        assert!(second_name.starts_with("scd-diagnostics-") && second_name.ends_with(".json"));
        assert_eq!(fs::read(&first).unwrap(), b"{\"a\":1}");
        assert_eq!(fs::read(&second).unwrap(), b"{\"a\":2}");
        let entries: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(entries.len(), 2);
    }
}
