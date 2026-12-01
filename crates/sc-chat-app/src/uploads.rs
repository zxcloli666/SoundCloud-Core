use std::collections::HashSet;

use sc_chat::{ChatError, ConvId, MediaKind, UploadState};
use sc_chat_media::{UploadChange, UploadStatus};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::Chat;
use crate::conv::media_src;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatUpload {
    pub id: Uuid,
    pub conv: ConvId,
    pub album: Uuid,
    pub kind: MediaKind,
    pub state: UploadState,
    pub percent: u8,
    pub error: Option<ChatError>,
    pub thumb: String,
}

impl ChatUpload {
    fn of(status: &UploadStatus) -> Self {
        Self {
            id: status.id,
            conv: status.conversation_id,
            album: status.album,
            kind: status.kind,
            state: status.state,
            percent: (status.progress.clamp(0.0, 1.0) * 100.0).round() as u8,
            error: status.error.clone(),
            thumb: media_src(status.preview_key, "upload-thumb"),
        }
    }
}

impl Chat {
    pub(crate) fn upload_moved(&self, change: UploadChange) {
        match change {
            UploadChange::Set { status } => self.upload_set(&status),
            UploadChange::Removed { id } => self.upload_removed(id),
        }
    }

    pub(crate) fn uploads_resync(&self) {
        let list = self.0.media.uploads().states().list();
        let known: HashSet<String> = list.iter().map(|status| status.id.to_string()).collect();
        for id in self.0.slices.uploads.ids() {
            if !known.contains(&id)
                && let Ok(id) = id.parse()
            {
                self.upload_removed(id);
            }
        }
        for status in &list {
            self.upload_set(status);
        }
    }

    fn upload_set(&self, status: &UploadStatus) {
        let conv = status.conversation_id;
        let view = ChatUpload::of(status);
        let backdrop = status.kind == MediaKind::Backdrop;
        let cooldown = match &status.error {
            Some(ChatError::BackdropCooldown { until }) if backdrop => Some(*until),
            _ => None,
        };
        {
            let mut state = self.state();
            state.media.insert(status.preview_key, conv);
            let family = &self.0.slices.uploads;
            let key = status.id.to_string();
            if family
                .read(&key, |current| *current != view)
                .unwrap_or(true)
            {
                family.set(&key, view);
            }
        }
        if let Some(until) = cooldown {
            self.limit_backdrop(conv, until);
        }
        if backdrop {
            self.publish_backdrop(conv);
        }
    }

    fn upload_removed(&self, id: Uuid) {
        let key = id.to_string();
        let Some(gone) = self.0.slices.uploads.get(&key) else {
            return;
        };
        let pruned = {
            let mut state = self.state();
            self.0.slices.uploads.remove(&key);
            let thread = state.threads.get_mut(&gone.conv);
            match thread {
                Some(thread) if thread.compose.attached.contains(&id) => {
                    let compose = &mut thread.compose;
                    compose.attached.retain(|known| *known != id);
                    if compose.attached.is_empty() {
                        compose.album = None;
                    }
                    true
                }
                _ => false,
            }
        };
        if pruned {
            self.publish_compose(gone.conv);
        }
        if gone.kind == MediaKind::Backdrop {
            self.publish_backdrop(gone.conv);
        }
    }

    pub(crate) fn forget_uploads(&self) {
        let family = &self.0.slices.uploads;
        for id in family.ids() {
            family.remove(&id);
        }
    }
}
