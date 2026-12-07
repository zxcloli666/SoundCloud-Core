use sc_chat::{ConvId, MessageAttachment};
use sc_chat_media::{MediaPhase, MediaStatus};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::{Chat, State};
use crate::conv::media_src;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatPictureState {
    #[default]
    Idle,
    Loading,
    Ready,
    Deleted,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatPicture {
    pub id: Uuid,
    pub state: ChatPictureState,
    pub src: String,
    pub thumb: String,
    pub placeholder: Option<String>,
    pub motion: Option<String>,
    pub width: u32,
    pub height: u32,
    pub retry_in_ms: Option<u64>,
}

fn state_of(status: Option<&MediaStatus>) -> (ChatPictureState, Option<u64>) {
    let Some(status) = status else {
        return (ChatPictureState::Idle, None);
    };
    let state = match status.phase {
        MediaPhase::Loading => ChatPictureState::Loading,
        MediaPhase::Ready => ChatPictureState::Ready,
        MediaPhase::Deleted => ChatPictureState::Deleted,
        MediaPhase::Lost => ChatPictureState::Lost,
    };
    (state, status.retry_in_ms)
}

impl Chat {
    pub(crate) fn publish_pictures(
        &self,
        state: &mut State,
        conv: ConvId,
        attachments: &[MessageAttachment],
    ) {
        let downloads = self.0.media.downloads().states();
        let family = &self.0.slices.pictures;
        let drawing = self.drawing();
        for attachment in attachments {
            let id = attachment.media_id;
            state.media.insert(id, conv);
            state.pictures.insert(id, conv);
            if !drawing {
                continue;
            }
            let (shown, retry_in_ms) = state_of(downloads.get(id).as_ref());
            let view = ChatPicture {
                id,
                state: shown,
                src: media_src(id, "image"),
                thumb: media_src(id, "thumb"),
                placeholder: (!attachment.thumbhash.is_empty())
                    .then(|| media_src(id, "placeholder")),
                motion: attachment.motion.then(|| media_src(id, "motion")),
                width: attachment.w,
                height: attachment.h,
                retry_in_ms,
            };
            let key = id.to_string();
            if family
                .read(&key, |current| *current != view)
                .unwrap_or(true)
            {
                family.set(&key, view);
            }
        }
    }

    pub(crate) fn picture_moved(&self, status: &MediaStatus) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        if !state.pictures.contains_key(&status.media_id) {
            return;
        }
        let (shown, retry_in_ms) = state_of(Some(status));
        let family = &self.0.slices.pictures;
        let key = status.media_id.to_string();
        let changed = family
            .read(&key, |current| {
                current.state != shown || current.retry_in_ms != retry_in_ms
            })
            .unwrap_or(false);
        if changed {
            family.update(&key, |picture| {
                picture.state = shown;
                picture.retry_in_ms = retry_in_ms;
            });
        }
    }

    pub(crate) fn drop_pictures(&self, state: &mut State, conv: ConvId) {
        let open = state.threads.contains_key(&conv) || state.galleries.contains_key(&conv);
        if open {
            return;
        }
        let family = &self.0.slices.pictures;
        state.pictures.retain(|id, owner| {
            let keep = *owner != conv;
            if !keep {
                family.remove(&id.to_string());
            }
            keep
        });
    }

    pub(crate) fn media_retry(&self, id: Uuid) {
        let downloads = self.0.media.downloads();
        downloads.forget(id);
        let state = self.state();
        if state.pictures.contains_key(&id) && self.drawing() {
            let family = &self.0.slices.pictures;
            let key = id.to_string();
            let changed = family
                .read(&key, |picture| {
                    picture.state != ChatPictureState::Idle || picture.retry_in_ms.is_some()
                })
                .unwrap_or(false);
            if changed {
                family.update(&key, |picture| {
                    picture.state = ChatPictureState::Idle;
                    picture.retry_in_ms = None;
                });
            }
        }
    }
}
