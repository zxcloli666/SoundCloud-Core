use sc_chat::{
    ChatError, ConvId, ConversationBackdrop, MediaKind, Millis, RoomBackdrop, UploadState,
};
use sc_chat_media::{UploadStatus, read_source};
use uuid::Uuid;

use crate::backdrop::ChatBackdrop;
use crate::chat::{Chat, State};
use crate::conv::media_src;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomAttachAccess {
    Open,
    HostStar,
    ModsOnly,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomAttachGate {
    pub access: RoomAttachAccess,
    pub muted_until: Option<Millis>,
}

impl Chat {
    pub async fn backdrop_set_room(
        &self,
        code: &str,
        conv: ConvId,
        preset: Option<String>,
    ) -> Result<(), ChatError> {
        self.prepare_clear(conv);
        let set = self
            .0
            .media
            .uploads()
            .set_backdrop(code, conv, preset)
            .await;
        self.backdrop_done(conv, set)
    }

    pub async fn backdrop_pick_room(
        &self,
        code: &str,
        conv: ConvId,
    ) -> Result<Option<Uuid>, ChatError> {
        let Some(path) = self
            .pick_backdrop()
            .await
            .map_err(|_| ChatError::Unavailable)?
        else {
            return Ok(None);
        };
        let ticket = self.prepare_start(conv);
        let upload = self
            .0
            .media
            .uploads()
            .backdrop(code, conv, async move { read_source(&path).await })
            .await;
        self.prepare_end(conv, ticket, None);
        self.backdrop_done(conv, upload.map(|view| view.map(|view| view.id)))
    }

    pub async fn backdrop_stored_room(
        &self,
        code: &str,
        conv: ConvId,
        source: ConvId,
        media_id: Uuid,
    ) -> Result<Option<Uuid>, ChatError> {
        let ticket = self.prepare_start(conv);
        let downloads = self.0.media.downloads().clone();
        let upload = self
            .0
            .media
            .uploads()
            .backdrop(code, conv, async move {
                downloads.original_of(source, media_id).await
            })
            .await;
        self.prepare_end(conv, ticket, upload.as_ref().err().cloned());
        self.backdrop_done(conv, upload.map(|view| view.map(|view| view.id)))
    }

    pub fn sync_room(
        &self,
        conv: ConvId,
        backdrop: Option<ConversationBackdrop>,
        cooldown_until: Option<Millis>,
        gate: RoomAttachGate,
    ) {
        {
            let mut state = self.state();
            state.backdrops.rooms.insert(conv, backdrop);
            state.room_gates.insert(conv, gate);
        }
        if let Some(until) = cooldown_until {
            self.limit_backdrop(conv, until);
        }
        self.publish_backdrop(conv);
    }

    pub fn sync_room_moderator(&self, conv: ConvId, moderator: bool) {
        let changed = {
            let mut state = self.state();
            if moderator {
                state.room_mods.insert(conv)
            } else {
                state.room_mods.remove(&conv)
            }
        };
        if changed {
            self.publish_thread(conv);
            self.publish_compose(conv);
        }
    }

    pub fn sync_room_host(&self, conv: ConvId, is_host: bool) {
        let changed = {
            let mut state = self.state();
            if is_host {
                state.room_hosts.insert(conv)
            } else {
                state.room_hosts.remove(&conv)
            }
        };
        if changed {
            self.publish_compose(conv);
        }
    }

    pub fn clear_room(&self, conv: ConvId) {
        let drop_slice = {
            let mut state = self.state();
            state.backdrops.rooms.remove(&conv);
            state.room_gates.remove(&conv);
            state.room_mods.remove(&conv);
            state.room_hosts.remove(&conv);
            !state.threads.contains_key(&conv)
        };
        if drop_slice {
            self.0.slices.backdrops.remove(&conv.to_string());
        } else {
            self.publish_backdrop(conv);
        }
    }
}

pub(crate) fn look_key(look: &RoomBackdrop) -> String {
    match look {
        RoomBackdrop::Image { media_id } => media_id.to_string(),
        RoomBackdrop::Preset { id } => format!("preset:{id}"),
    }
}

pub(crate) fn backdrop_view(
    state: &mut State,
    conv: ConvId,
    backdrop: Option<ConversationBackdrop>,
    uploads: &[UploadStatus],
    now: Millis,
) -> ChatBackdrop {
    let upload = uploads
        .iter()
        .filter(|upload| upload.conversation_id == conv && upload.kind == MediaKind::Backdrop)
        .find(|upload| upload.state != UploadState::Committed)
        .map(|upload| upload.id);
    let limited_until = state
        .backdrops
        .limited
        .get(&conv)
        .copied()
        .filter(|until| *until > now);
    let preparing = state.backdrops.preparing.contains_key(&conv);
    let stored_error = state.backdrops.stored_errors.get(&conv).cloned();
    let mut view = ChatBackdrop {
        preparing,
        upload,
        stored_error,
        limited_until,
        ..ChatBackdrop::default()
    };
    if let Some(backdrop) = backdrop {
        let key = format!("{conv}:{}", look_key(&backdrop.look));
        view.hidden = state.backdrops.hidden.contains_key(&key);
        view.by = Some(backdrop.by);
        match backdrop.look {
            RoomBackdrop::Image { media_id } => {
                state.media.insert(media_id, conv);
                view.media_id = Some(media_id);
                view.src = Some(media_src(media_id, "image"));
            }
            RoomBackdrop::Preset { id } => view.preset = Some(id),
        }
    }
    view
}
