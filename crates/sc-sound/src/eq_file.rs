use sc_app::{FileFilter, OpenSpec, PickKind, PickText, SaveSpec};
use sc_audio::eq;
use sc_rpc::RpcError;

use crate::sound::Sound;
use crate::transfer::{EqFileFormat, EqImported};

pub const EQ_OPEN_EXTENSIONS: [&str; 2] = ["txt", "peace"];
pub const EQ_SAVE_EXTENSIONS: [&str; 1] = ["txt"];
pub const EQ_FILE_MAX: u64 = 1024 * 1024;

impl Sound {
    pub async fn import_eq_pick(&self, text: PickText) -> Result<Option<EqImported>, RpcError> {
        let spec = OpenSpec {
            kind: PickKind::File,
            title: text.title,
            filter: Some(FileFilter::new(text.label, &EQ_OPEN_EXTENSIONS)),
            directory: None,
        };
        let Some(path) = self.0.picker.open(spec).await?.into_iter().next() else {
            return Ok(None);
        };
        let size = tokio::fs::metadata(&path).await.map_err(unreadable)?.len();
        if size > EQ_FILE_MAX {
            return Err(RpcError::new("too_large", "the EQ file is too large"));
        }
        let bytes = tokio::fs::read(&path).await.map_err(unreadable)?;
        self.import_eq(&eq::decode(&bytes)).map(Some)
    }

    pub async fn save_eq_pick(
        &self,
        format: EqFileFormat,
        text: PickText,
    ) -> Result<bool, RpcError> {
        let name = match format {
            EqFileFormat::Apo => "soundcloud-eq.txt",
            EqFileFormat::Graphic => "soundcloud-graphiceq.txt",
        };
        let spec = SaveSpec {
            title: text.title,
            name: name.to_owned(),
            filter: Some(FileFilter::new(text.label, &EQ_SAVE_EXTENSIONS)),
            directory: None,
        };
        let Some(path) = self.0.picker.save(spec).await? else {
            return Ok(false);
        };
        tokio::fs::write(&path, self.export_eq(format))
            .await
            .map_err(|error| RpcError::new("write_failed", error.to_string()))?;
        Ok(true)
    }
}

fn unreadable(error: std::io::Error) -> RpcError {
    RpcError::new("unreadable", error.to_string())
}
