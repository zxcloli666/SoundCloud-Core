mod effects;
mod track_sound;

use std::fs;
use std::path::Path;

use sc_store::legacy::{ZustandDoc, parse_zustand};

pub(crate) use effects::import as import_effects;
pub(crate) use track_sound::import as import_track_sound;

fn read(data_dir: &Path, file: &str) -> Option<ZustandDoc> {
    let path = data_dir.join(file);
    let bytes = fs::read(&path).ok()?;
    match parse_zustand(&bytes) {
        Ok(doc) => Some(doc),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "[Sound] old file is unreadable");
            None
        }
    }
}
