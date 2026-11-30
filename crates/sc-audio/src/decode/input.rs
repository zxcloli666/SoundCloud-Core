use std::path::PathBuf;

use tokio::task;

use super::Bytes;
use crate::error::Error;

pub enum Input {
    Path(PathBuf),
    Bytes(Bytes),
}

impl Input {
    pub async fn read(self) -> Result<Bytes, Error> {
        match self {
            Input::Bytes(bytes) => Ok(bytes),
            Input::Path(path) => task::spawn_blocking(move || {
                std::fs::read(&path)
                    .map(Bytes::from)
                    .map_err(|error| Error::Read {
                        path: path.display().to_string(),
                        message: error.to_string(),
                    })
            })
            .await
            .map_err(|error| Error::Task(error.to_string()))?,
        }
    }
}
