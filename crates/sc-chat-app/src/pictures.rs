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
    Failed,
    Deleted,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatPicture {
    pub id: Uuid,
    pub state: ChatPictureState,
    pub full_state: ChatPictureState,
    pub rev: u32,
    pub src: String,
    pub thumb: String,
    pub placeholder: Option<String>,
    pub motion: Option<String>,
    pub animated: bool,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub retry_in_ms: Option<u64>,
}

fn phase_to_state(phase: MediaPhase) -> ChatPictureState {
    match phase {
        MediaPhase::Loading => ChatPictureState::Loading,
        MediaPhase::Ready => ChatPictureState::Ready,
        MediaPhase::Failed => ChatPictureState::Failed,
        MediaPhase::Deleted => ChatPictureState::Deleted,
        MediaPhase::Lost => ChatPictureState::Lost,
    }
}

fn state_of(status: Option<&MediaStatus>) -> (ChatPictureState, ChatPictureState, Option<u64>) {
    let Some(status) = status else {
        return (ChatPictureState::Idle, ChatPictureState::Idle, None);
    };
    let state = phase_to_state(status.phase);
    let full_state = status
        .full_phase
        .map_or(ChatPictureState::Idle, phase_to_state);
    (state, full_state, status.retry_in_ms)
}

fn picture_view(
    attachment: &MessageAttachment,
    status: Option<&MediaStatus>,
    rev: u32,
) -> ChatPicture {
    let id = attachment.media_id;
    let (shown, full_state, retry_in_ms) = state_of(status);
    ChatPicture {
        id,
        state: shown,
        full_state,
        rev,
        src: media_src(id, "image"),
        thumb: media_src(id, "thumb"),
        placeholder: (!attachment.thumbhash.is_empty()).then(|| media_src(id, "placeholder")),
        motion: attachment.motion.then(|| media_src(id, "motion")),
        animated: attachment.motion,
        size: attachment.size,
        width: attachment.w,
        height: attachment.h,
        retry_in_ms,
    }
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
            state.pictures.insert(id, (conv, attachment.clone()));
            if !drawing {
                continue;
            }
            let rev = state.picture_revs.get(&id).copied().unwrap_or(0);
            let view = picture_view(attachment, downloads.get(id).as_ref(), rev);
            let key = id.to_string();
            if family
                .read(&key, |current| *current != view)
                .unwrap_or(true)
            {
                family.set(&key, view);
            }
        }
    }

    pub(crate) fn pictures_resync(&self) {
        if !self.drawing() {
            return;
        }
        let downloads = self.0.media.downloads().states();
        let family = &self.0.slices.pictures;
        let entries: Vec<(MessageAttachment, u32)> = {
            let state = self.state();
            state
                .pictures
                .values()
                .map(|(_, attachment)| {
                    let rev = state
                        .picture_revs
                        .get(&attachment.media_id)
                        .copied()
                        .unwrap_or(0);
                    (attachment.clone(), rev)
                })
                .collect()
        };
        for (attachment, rev) in &entries {
            let id = attachment.media_id;
            let view = picture_view(attachment, downloads.get(id).as_ref(), *rev);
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
        let (shown, full_state, retry_in_ms) = state_of(Some(status));
        let family = &self.0.slices.pictures;
        let key = status.media_id.to_string();
        let changed = family
            .read(&key, |current| {
                current.state != shown
                    || current.full_state != full_state
                    || current.retry_in_ms != retry_in_ms
            })
            .unwrap_or(false);
        if changed {
            family.update(&key, |picture| {
                picture.state = shown;
                picture.full_state = full_state;
                picture.retry_in_ms = retry_in_ms;
            });
        }
    }

    pub(crate) fn mark_pictures_deleted(&self, ids: &[Uuid]) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let family = &self.0.slices.pictures;
        for id in ids {
            if !state.pictures.contains_key(id) {
                continue;
            }
            let key = id.to_string();
            let changed = family
                .read(&key, |picture| {
                    picture.state != ChatPictureState::Deleted || picture.retry_in_ms.is_some()
                })
                .unwrap_or(false);
            if changed {
                family.update(&key, |picture| {
                    picture.state = ChatPictureState::Deleted;
                    picture.full_state = ChatPictureState::Deleted;
                    picture.retry_in_ms = None;
                });
            }
        }
    }

    pub(crate) fn revive_pictures(&self, ids: &[Uuid]) {
        let downloads = self.0.media.downloads();
        for id in ids {
            downloads.forget(*id);
        }
        let mut state = self.state();
        let drawing = self.drawing();
        let family = &self.0.slices.pictures;
        for id in ids {
            let rev = state.picture_revs.entry(*id).or_insert(0);
            *rev = rev.wrapping_add(1);
            let next_rev = *rev;
            if !drawing || !state.pictures.contains_key(id) {
                continue;
            }
            let key = id.to_string();
            family.update(&key, |picture| {
                picture.state = ChatPictureState::Idle;
                picture.full_state = ChatPictureState::Idle;
                picture.rev = next_rev;
                picture.retry_in_ms = None;
            });
        }
    }

    pub(crate) fn drop_pictures(&self, state: &mut State, conv: ConvId) {
        let open = state.threads.contains_key(&conv) || state.galleries.contains_key(&conv);
        if open {
            return;
        }
        let family = &self.0.slices.pictures;
        state.pictures.retain(|id, (owner, _)| {
            let keep = *owner != conv;
            if !keep {
                family.remove(&id.to_string());
            }
            keep
        });
    }

    pub(crate) fn media_retry(&self, id: Uuid) {
        self.revive_pictures(&[id]);
    }
}
