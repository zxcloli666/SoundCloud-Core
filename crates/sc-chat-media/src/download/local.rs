use std::path::{Path, PathBuf};

use sc_chat::store::MediaUpload;
use sc_chat::{ChatError, ChatResult};

use super::engine::Downloads;
use super::open::{self, Opened};
use super::{Fetched, MediaKey, Part};

impl Downloads {
    pub(super) async fn upload(&self, key: MediaKey, part: Part) -> ChatResult<Fetched> {
        let store = self.chat.store().ok_or(ChatError::NotReady)?;
        let found = tokio::task::spawn_blocking(move || store.upload(key.media_id))
            .await
            .map_err(|_| ChatError::Internal)??;
        match found {
            Some(upload) if upload.conversation_id == key.conversation_id => {
                self.local(upload, part).await
            }
            _ => Ok(Fetched::Lost),
        }
    }

    pub async fn local(&self, upload: MediaUpload, part: Part) -> ChatResult<Fetched> {
        let (part, name) = match (part, &upload.thumb_ref, &upload.motion_ref) {
            (Part::Thumb, Some(thumb), _) => (Part::Thumb, thumb.clone()),
            (Part::Motion, _, Some(motion)) => (Part::Motion, motion.clone()),
            _ => (Part::Image, upload.image_ref.clone()),
        };
        let Some(path) = file(&self.uploads, &name) else {
            return Ok(Fetched::Lost);
        };
        let Ok(cipher) = tokio::fs::read(&path).await else {
            return Ok(Fetched::Lost);
        };
        match open::sealed(self.worker.clone(), cipher, upload.attachment, part).await {
            Opened::Image(picture) => Ok(Fetched::Image(picture)),
            Opened::Busy => Err(ChatError::Busy { retry_ms: 1_000 }),
            Opened::Bad => Ok(Fetched::Lost),
        }
    }
}

fn file(dir: &Path, name: &str) -> Option<PathBuf> {
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.');
    plain.then(|| dir.join(name))
}
