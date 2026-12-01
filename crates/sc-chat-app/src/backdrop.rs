use std::collections::HashMap;

use sc_chat::{ChatError, ConvId, MediaKind, Millis, RoomBackdrop, UploadState, UserId};
use sc_chat_media::{Source, read_source};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::{Chat, State};
use crate::conv::media_src;
use crate::error::rpc_error;
use crate::legacy::kept;
use crate::saved;

pub(crate) const HIDDEN_FILE: &str = "backdrop.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatBackdrop {
    pub preset: Option<String>,
    pub src: Option<String>,
    pub by: Option<UserId>,
    pub hidden: bool,
    pub upload: Option<Uuid>,
    pub limited_until: Option<Millis>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Hidden {
    pub(crate) hidden: HashMap<String, Millis>,
}

#[derive(Debug, Default)]
pub(crate) struct Backdrops {
    pub(crate) hidden: HashMap<String, Millis>,
    pub(crate) limited: HashMap<ConvId, Millis>,
}

fn look_key(look: &RoomBackdrop) -> String {
    match look {
        RoomBackdrop::Image { media_id } => media_id.to_string(),
        RoomBackdrop::Preset { id } => format!("preset:{id}"),
    }
}

impl Chat {
    pub(crate) async fn backdrop_pick(&self, conv: ConvId) -> Result<Option<Uuid>, RpcError> {
        let Some(path) = self.pick_image(false).await?.into_iter().next() else {
            return Ok(None);
        };
        let upload = self
            .0
            .media
            .uploads()
            .chat_backdrop(conv, async move { read_source(&path).await })
            .await;
        self.backdrop_done(conv, upload.map(|view| view.map(|view| view.id)))
            .map_err(rpc_error)
    }

    pub(crate) async fn backdrop_set(
        &self,
        conv: ConvId,
        preset: Option<String>,
    ) -> Result<(), ChatError> {
        let set = self.0.media.uploads().set_chat_backdrop(conv, preset).await;
        self.backdrop_done(conv, set)
    }

    pub(crate) async fn avatar_pick(&self, conv: ConvId) -> Result<Option<Uuid>, RpcError> {
        let Some(path) = self.pick_image(false).await?.into_iter().next() else {
            return Ok(None);
        };
        let view = self
            .0
            .media
            .uploads()
            .avatar(conv, Source::Path(path))
            .await
            .map_err(rpc_error)?;
        Ok(Some(view.id))
    }

    fn backdrop_done<T>(&self, conv: ConvId, done: Result<T, ChatError>) -> Result<T, ChatError> {
        if let Err(ChatError::BackdropCooldown { until }) = &done {
            self.limit_backdrop(conv, *until);
        }
        self.publish_backdrop(conv);
        done
    }

    pub(crate) fn backdrop_hide(&self, conv: ConvId, hidden: bool) {
        let now = self.0.clock.now_ms();
        {
            let mut state = self.state();
            let look = state
                .threads
                .get(&conv)
                .and_then(|thread| thread.summary.as_ref()?.backdrop.as_ref())
                .map(|backdrop| look_key(&backdrop.look));
            let Some(look) = look else {
                return;
            };
            let key = format!("{conv}:{look}");
            let map = &mut state.backdrops.hidden;
            match hidden {
                true => map.insert(key, now),
                false => map.remove(&key),
            };
            let fresh = kept(std::mem::take(map), now);
            *map = fresh.clone();
            saved::write(&self.0.dir.join(HIDDEN_FILE), &Hidden { hidden: fresh });
        }
        self.publish_backdrop(conv);
    }

    pub(crate) fn limit_backdrop(&self, conv: ConvId, until: Millis) {
        let now = self.0.clock.now_ms();
        if until <= now {
            return;
        }
        let known = self.state().backdrops.limited.insert(conv, until);
        if known == Some(until) {
            return;
        }
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock
                .sleep(u64::try_from(until - clock.now_ms()).unwrap_or(0))
                .await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            let lapsed = {
                let mut state = chat.state();
                let ours = state.backdrops.limited.get(&conv) == Some(&until);
                if ours {
                    state.backdrops.limited.remove(&conv);
                }
                ours
            };
            if lapsed {
                chat.publish_backdrop(conv);
            }
        });
    }

    pub(crate) fn publish_backdrop(&self, conv: ConvId) {
        let now = self.0.clock.now_ms();
        let uploads = self.0.media.uploads().states().list();
        let mut state = self.state();
        let Some(view) = backdrop_view(&mut state, conv, &uploads, now) else {
            return;
        };
        let family = &self.0.slices.backdrops;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != view)
            .unwrap_or(true)
        {
            family.set(&key, view);
        }
    }
}

fn backdrop_view(
    state: &mut State,
    conv: ConvId,
    uploads: &[sc_chat_media::UploadStatus],
    now: Millis,
) -> Option<ChatBackdrop> {
    let backdrop = state
        .threads
        .get(&conv)?
        .summary
        .as_ref()
        .and_then(|summary| summary.backdrop.clone());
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
    let mut view = ChatBackdrop {
        upload,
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
                view.src = Some(media_src(media_id, "image"));
            }
            RoomBackdrop::Preset { id } => view.preset = Some(id),
        }
    }
    Some(view)
}
