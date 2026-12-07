use std::collections::HashMap;

use sc_chat::{
    BackdropReport, ChatError, ConvId, ConversationBackdrop, Millis, ReportReason, UserId,
};
use sc_chat_media::{Source, read_source};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::{Chat, State};
use crate::error::rpc_error;
use crate::legacy::kept;
use crate::saved;

pub(crate) const HIDDEN_FILE: &str = "backdrop.json";
pub(crate) const BACKDROP_KINDS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatBackdrop {
    pub preset: Option<String>,
    pub media_id: Option<Uuid>,
    pub src: Option<String>,
    pub by: Option<UserId>,
    pub hidden: bool,
    pub preparing: bool,
    pub upload: Option<Uuid>,
    pub stored_error: Option<ChatError>,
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
    pub(crate) preparing: HashMap<ConvId, u64>,
    pub(crate) stored_errors: HashMap<ConvId, ChatError>,
    pub(crate) rooms: HashMap<ConvId, Option<ConversationBackdrop>>,
    pub(crate) ticket: u64,
}

fn active_backdrop(state: &State, conv: ConvId) -> Option<Option<ConversationBackdrop>> {
    if let Some(room) = state.backdrops.rooms.get(&conv) {
        return Some(room.clone());
    }
    let thread = state.threads.get(&conv)?;
    Some(
        thread
            .summary
            .as_ref()
            .and_then(|summary| summary.backdrop.clone()),
    )
}

impl Chat {
    pub(crate) async fn backdrop_pick(&self, conv: ConvId) -> Result<Option<Uuid>, RpcError> {
        let Some(path) = self.pick_backdrop().await? else {
            return Ok(None);
        };
        let ticket = self.prepare_start(conv);
        let upload = self
            .0
            .media
            .uploads()
            .chat_backdrop(conv, async move { read_source(&path).await })
            .await;
        self.prepare_end(conv, ticket, None);
        self.backdrop_done(conv, upload.map(|view| view.map(|view| view.id)))
            .map_err(rpc_error)
    }

    pub(crate) async fn backdrop_stored(
        &self,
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
            .chat_backdrop(conv, async move {
                downloads.original_of(source, media_id).await
            })
            .await;
        self.prepare_end(conv, ticket, upload.as_ref().err().cloned());
        self.backdrop_done(conv, upload.map(|view| view.map(|view| view.id)))
    }

    pub(crate) async fn backdrop_set(
        &self,
        conv: ConvId,
        preset: Option<String>,
    ) -> Result<(), ChatError> {
        self.prepare_clear(conv);
        let set = self.0.media.uploads().set_chat_backdrop(conv, preset).await;
        self.backdrop_done(conv, set)
    }

    pub async fn backdrop_stop(&self, conv: ConvId) -> Result<(), ChatError> {
        self.prepare_clear(conv);
        let stopped = self.0.media.uploads().stop_backdrop(conv).await;
        self.publish_backdrop(conv);
        stopped
    }

    pub async fn backdrop_report(
        &self,
        conv: ConvId,
        media_id: Uuid,
        reason: ReportReason,
        comment: Option<String>,
    ) -> Result<(), ChatError> {
        self.0
            .runtime
            .report_backdrop(BackdropReport {
                conversation_id: conv,
                media_id,
                reason,
                comment,
            })
            .await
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

    pub(crate) fn prepare_start(&self, conv: ConvId) -> u64 {
        let ticket = {
            let mut state = self.state();
            state.backdrops.ticket += 1;
            let ticket = state.backdrops.ticket;
            state.backdrops.preparing.insert(conv, ticket);
            state.backdrops.stored_errors.remove(&conv);
            ticket
        };
        self.publish_backdrop(conv);
        ticket
    }

    pub(crate) fn prepare_end(&self, conv: ConvId, ticket: u64, error: Option<ChatError>) {
        let changed = {
            let mut state = self.state();
            if state.backdrops.preparing.get(&conv) != Some(&ticket) {
                false
            } else {
                state.backdrops.preparing.remove(&conv);
                if let Some(error) = error {
                    state.backdrops.stored_errors.insert(conv, error);
                }
                true
            }
        };
        if changed {
            self.publish_backdrop(conv);
        }
    }

    pub(crate) fn prepare_clear(&self, conv: ConvId) {
        let changed = {
            let mut state = self.state();
            let a = state.backdrops.preparing.remove(&conv).is_some();
            let b = state.backdrops.stored_errors.remove(&conv).is_some();
            a || b
        };
        if changed {
            self.publish_backdrop(conv);
        }
    }

    pub(crate) fn backdrop_done<T>(
        &self,
        conv: ConvId,
        done: Result<T, ChatError>,
    ) -> Result<T, ChatError> {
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
            let look = active_backdrop(&state, conv)
                .flatten()
                .map(|backdrop| crate::room_sync::look_key(&backdrop.look));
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
        if !self.drawing() {
            return;
        }
        let now = self.0.clock.now_ms();
        let uploads = self.0.media.uploads().states().list();
        let mut state = self.state();
        let Some(backdrop) = active_backdrop(&state, conv) else {
            return;
        };
        let view = crate::room_sync::backdrop_view(&mut state, conv, backdrop, &uploads, now);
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
