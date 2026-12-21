use std::collections::HashSet;

use sc_chat::{ChatError, ConvId, MediaKind, Millis, UploadState};
use sc_chat_media::{UploadChange, UploadStatus};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::Chat;
use crate::conv::media_src;
use crate::error::rpc_error;
pub use crate::upload_error::ChatFailureAction;
use crate::upload_error::failure_action;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatUpload {
    pub id: Uuid,
    pub conv: ConvId,
    pub album: Uuid,
    pub position: u32,
    pub kind: MediaKind,
    pub state: UploadState,
    pub percent: u8,
    pub bytes_sent: u64,
    pub bytes_total: u64,
    pub updated_at: Millis,
    pub staged: bool,
    pub error: Option<ChatError>,
    pub failure_action: Option<ChatFailureAction>,
    pub retry_after_ms: Option<u64>,
    pub quota_used: Option<u64>,
    pub quota_limit: Option<u64>,
    pub thumb: String,
    pub motion: Option<String>,
}

impl ChatUpload {
    fn of(status: &UploadStatus, staged: bool) -> Self {
        let percent = match status.state {
            UploadState::Uploaded | UploadState::Committed => 100,
            UploadState::Queued | UploadState::Reserved => 0,
            _ => (status.progress.clamp(0.0, 0.99) * 100.0).round() as u8,
        };
        let thumb_variant = match status.kind {
            MediaKind::Image => "upload-thumb",
            _ => "upload-image",
        };
        let (retry_after_ms, quota_used, quota_limit) = match &status.error {
            Some(ChatError::Busy { retry_ms }) => (Some(*retry_ms), None, None),
            Some(ChatError::SlowMode { retry_ms }) => (Some(*retry_ms), None, None),
            Some(ChatError::QuotaExceeded { used, quota }) => (None, Some(*used), Some(*quota)),
            _ => (None, None, None),
        };
        Self {
            id: status.id,
            conv: status.conversation_id,
            album: status.album,
            position: status.position,
            kind: status.kind,
            state: status.state,
            percent,
            bytes_sent: status.bytes_sent,
            bytes_total: status.bytes_total,
            updated_at: status.updated_at,
            staged,
            failure_action: failure_action(status.error.as_ref(), status.state),
            retry_after_ms,
            quota_used,
            quota_limit,
            error: status.error.clone(),
            thumb: media_src(status.preview_key, thumb_variant),
            motion: status
                .motion
                .then(|| media_src(status.preview_key, "upload-motion")),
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
        let known: HashSet<Uuid> = list.iter().map(|status| status.id).collect();
        let stale: Vec<Uuid> = {
            let state = self.state();
            state
                .uploads
                .keys()
                .filter(|id| !known.contains(id))
                .copied()
                .collect()
        };
        for id in stale {
            self.upload_removed(id);
        }
        for status in &list {
            self.upload_set(status);
        }
        self.republish_uploads();
    }

    pub(crate) fn republish_uploads(&self) {
        if !self.drawing() {
            return;
        }
        let snapshot: Vec<(String, ChatUpload)> = {
            let state = self.state();
            state
                .uploads
                .values()
                .map(|upload| (upload.id.to_string(), upload.clone()))
                .collect()
        };
        let family = &self.0.slices.uploads;
        let kept: HashSet<String> = snapshot.iter().map(|(key, _)| key.clone()).collect();
        for key in family.ids() {
            if !kept.contains(&key) {
                family.remove(&key);
            }
        }
        for (key, view) in snapshot {
            if family
                .read(&key, |current| *current != view)
                .unwrap_or(true)
            {
                family.set(&key, view);
            }
        }
    }

    pub(crate) fn mark_album_posted(&self, album: Uuid) {
        let changed: Vec<(String, ChatUpload)> = {
            let mut state = self.state();
            state.posted_albums.insert(album);
            let mut out = Vec::new();
            for upload in state.uploads.values_mut() {
                if upload.album == album && upload.staged {
                    upload.staged = false;
                    out.push((upload.id.to_string(), upload.clone()));
                }
            }
            out
        };
        if self.drawing() {
            let family = &self.0.slices.uploads;
            for (key, view) in changed {
                if family
                    .read(&key, |current| *current != view)
                    .unwrap_or(true)
                {
                    family.set(&key, view);
                }
            }
        }
    }

    pub(crate) async fn upload_retry_many(&self, ids: Vec<Uuid>) -> Result<(), RpcError> {
        let uploads = self.0.media.uploads().clone();
        let mut first_err = None;
        for id in ids {
            match uploads.retry(id).await {
                Ok(()) => uploads.states().retried(id),
                Err(error) => {
                    if first_err.is_none() {
                        first_err = Some(error);
                    }
                }
            }
        }
        first_err.map_or(Ok(()), |error| Err(rpc_error(error)))
    }

    fn upload_set(&self, status: &UploadStatus) {
        let conv = status.conversation_id;
        let backdrop = status.kind == MediaKind::Backdrop;
        let cooldown = match &status.error {
            Some(ChatError::BackdropCooldown { until }) if backdrop => Some(*until),
            _ => None,
        };
        let drawing = self.drawing();
        {
            let mut state = self.state();
            state.media.insert(status.preview_key, conv);
            let staged =
                status.kind == MediaKind::Image && !state.posted_albums.contains(&status.album);
            let view = ChatUpload::of(status, staged);
            state.uploads.insert(status.id, view.clone());
            if drawing {
                let family = &self.0.slices.uploads;
                let key = status.id.to_string();
                if family
                    .read(&key, |current| *current != view)
                    .unwrap_or(true)
                {
                    family.set(&key, view);
                }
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
        let drawing = self.drawing();
        let (gone, pruned) = {
            let mut state = self.state();
            let gone = state.uploads.remove(&id);
            if drawing {
                self.0.slices.uploads.remove(&key);
            }
            let Some(gone) = gone else {
                return;
            };
            let pruned = match state.threads.get_mut(&gone.conv) {
                Some(thread) if thread.compose.attached.contains(&id) => {
                    let compose = &mut thread.compose;
                    compose.attached.retain(|known| *known != id);
                    if compose.attached.is_empty() {
                        compose.album = None;
                    }
                    true
                }
                _ => false,
            };
            (gone, pruned)
        };
        if pruned {
            self.publish_compose(gone.conv);
        }
        if gone.kind == MediaKind::Backdrop {
            self.publish_backdrop(gone.conv);
        }
    }

    pub(crate) fn forget_uploads(&self) {
        {
            let mut state = self.state();
            state.uploads.clear();
            state.posted_albums.clear();
        }
        let family = &self.0.slices.uploads;
        for id in family.ids() {
            family.remove(&id);
        }
    }
}
