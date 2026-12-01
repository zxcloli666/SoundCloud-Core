use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use image::RgbaImage;

use crate::error::AppIconError;
use crate::picture;

pub(crate) const FILE: &str = "app-icon.png";

#[derive(Clone)]
pub(crate) struct Stored {
    pub image: Arc<RgbaImage>,
    pub png: Bytes,
}

pub(crate) fn load(dir: &Path) -> Option<Stored> {
    let bytes = match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(%error, "failed to read the saved app icon");
            return None;
        }
    };
    match picture::prepare(&bytes) {
        Ok((image, png)) => Some(Stored {
            image: Arc::new(image),
            png: Bytes::from(png),
        }),
        Err(error) => {
            tracing::warn!(%error, "ignoring the invalid saved app icon");
            None
        }
    }
}

pub(crate) fn save(dir: &Path, png: &[u8]) -> Result<(), AppIconError> {
    std::fs::create_dir_all(dir).map_err(io)?;
    let temp = dir.join(format!(".{FILE}.{}.tmp", std::process::id()));
    if let Err(error) = std::fs::write(&temp, png) {
        let _ = std::fs::remove_file(&temp);
        return Err(io(error));
    }
    std::fs::rename(&temp, dir.join(FILE)).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        io(error)
    })
}

pub(crate) fn remove(dir: &Path) -> Result<(), AppIconError> {
    match std::fs::remove_file(dir.join(FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io(error)),
    }
}

pub(crate) fn read_picture(path: &Path) -> Result<(RgbaImage, Vec<u8>), AppIconError> {
    let meta = std::fs::metadata(path).map_err(io)?;
    if meta.len() == 0 {
        return Err(AppIconError::Empty);
    }
    if meta.len() > picture::MAX_BYTES as u64 {
        return Err(AppIconError::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(io)?;
    picture::prepare(&bytes)
}

fn io(error: std::io::Error) -> AppIconError {
    AppIconError::Io(error.kind().to_string())
}
