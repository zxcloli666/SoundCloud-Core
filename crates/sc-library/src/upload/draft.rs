use std::path::PathBuf;

use sc_app::{FileFilter, OpenSpec, PickKind, PickText};
use sc_rpc::RpcError;
use serde::Serialize;
use ts_rs::TS;

use crate::library::Library;
use crate::upload::send::file_name_of;
use crate::upload::{
    ARTWORK_EXTENSIONS, AUDIO_EXTENSIONS, UploadFields, UploadRequest, title_from_file,
};

pub const UPLOAD_DRAFT_KEY: &str = "library.upload_draft";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct UploadDraft {
    pub audio: Option<String>,
    pub artwork: Option<String>,
    pub title: Option<String>,
}

#[derive(Default)]
pub(crate) struct Draft {
    audio: Option<PathBuf>,
    artwork: Option<PathBuf>,
}

impl Draft {
    fn view(&self) -> UploadDraft {
        UploadDraft {
            audio: self.audio.as_deref().map(file_name_of),
            artwork: self.artwork.as_deref().map(file_name_of),
            title: self
                .audio
                .as_deref()
                .map(|path| title_from_file(&path.to_string_lossy())),
        }
    }
}

impl Library {
    pub async fn upload_audio_pick(&self, text: PickText) -> Result<bool, RpcError> {
        let Some(path) = self.pick_upload_file(text, &AUDIO_EXTENSIONS).await? else {
            return Ok(false);
        };
        self.edit_draft(|draft| draft.audio = Some(path));
        Ok(true)
    }

    pub async fn upload_artwork_pick(&self, text: PickText) -> Result<bool, RpcError> {
        let Some(path) = self.pick_upload_file(text, &ARTWORK_EXTENSIONS).await? else {
            return Ok(false);
        };
        self.edit_draft(|draft| draft.artwork = Some(path));
        Ok(true)
    }

    pub fn upload_artwork_drop(&self) {
        self.edit_draft(|draft| draft.artwork = None);
    }

    pub fn upload_draft_drop(&self) {
        self.edit_draft(|draft| *draft = Draft::default());
    }

    pub fn start_drafted_upload(&self, fields: UploadFields) -> Result<String, RpcError> {
        let (audio, artwork) = {
            let uploads = self.uploads();
            (uploads.draft.audio.clone(), uploads.draft.artwork.clone())
        };
        let Some(path) = audio else {
            return Err(RpcError::new("no_audio", "no audio file is chosen"));
        };
        let id = self.start_upload(UploadRequest {
            path,
            artwork,
            fields,
        })?;
        self.upload_draft_drop();
        Ok(id)
    }

    pub fn upload_ids(&self) -> Vec<String> {
        self.0.upload_ids.get()
    }

    pub fn upload(&self, id: &str) -> Option<super::Upload> {
        self.0.uploads.get(id)
    }

    async fn pick_upload_file(
        &self,
        text: PickText,
        extensions: &[&str],
    ) -> Result<Option<PathBuf>, RpcError> {
        let spec = OpenSpec {
            kind: PickKind::File,
            title: text.title,
            filter: Some(FileFilter::new(text.label, extensions)),
            directory: None,
        };
        Ok(self.0.picker.open(spec).await?.into_iter().next())
    }

    fn edit_draft(&self, edit: impl FnOnce(&mut Draft)) {
        let view = {
            let mut uploads = self.uploads();
            edit(&mut uploads.draft);
            uploads.draft.view()
        };
        self.0.upload_draft.set(view);
    }
}
