use std::fs;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

pub(crate) fn write<T: Serialize>(path: &Path, value: &T) {
    let written = serde_json::to_vec(value)
        .map_err(std::io::Error::other)
        .and_then(|raw| {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let next = path.with_extension("json.next");
            fs::write(&next, raw)?;
            fs::rename(&next, path)
        });
    if let Err(error) = written {
        tracing::warn!(%error, "chat file was not saved");
    }
}
