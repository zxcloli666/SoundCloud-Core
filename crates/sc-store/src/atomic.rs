use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::Error;

pub(crate) fn doc_file_name(name: &str) -> Result<String, Error> {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '\0'])
        || name.contains("..")
    {
        return Err(Error::InvalidName(name.to_string()));
    }
    if name.ends_with(".json") {
        if name == ".json" {
            return Err(Error::InvalidName(name.to_string()));
        }
        return Ok(name.to_string());
    }
    Ok(format!("{name}.json"))
}

pub(crate) fn broken_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".broken");
    PathBuf::from(name)
}

pub(crate) fn temp_path(path: &Path, seq: u64) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{}.{seq}.tmp", std::process::id()));
    PathBuf::from(name)
}

pub(crate) fn write_temp(path: &Path, bytes: &[u8], seq: u64) -> Result<PathBuf, Error> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_path(path, seq);
    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp);
        return Err(err.into());
    }
    Ok(temp)
}

pub(crate) fn commit_temp(temp: &Path, target: &Path) -> Result<(), Error> {
    if let Err(err) = fs::rename(temp, target) {
        let _ = fs::remove_file(temp);
        return Err(err.into());
    }
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

pub(crate) fn write(path: &Path, bytes: &[u8], seq: u64) -> Result<(), Error> {
    let temp = write_temp(path, bytes, seq)?;
    commit_temp(&temp, path)
}

pub(crate) fn keep_aside_broken(path: &Path) -> Option<PathBuf> {
    let broken = broken_path(path);
    if broken.exists() {
        tracing::warn!(
            path = %path.display(),
            broken = %broken.display(),
            "broken doc backup already exists, keeping original backup"
        );
        return None;
    }
    match fs::rename(path, &broken) {
        Ok(()) => {
            tracing::warn!(
                path = %path.display(),
                broken = %broken.display(),
                "moved broken doc aside"
            );
            Some(broken)
        }
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                broken = %broken.display(),
                %err,
                "failed to move broken doc aside"
            );
            None
        }
    }
}
