use sc_chat::{
    ChatError, ConvId, MessageBody, MessagesOrigin, ReportReason, RoomCover, RoomImages,
    RoomModeration, RoomPreview, RoomSettingsPatch, SystemKind,
};
use sc_model::Track;
use sc_player::QueueOrigin;
use uuid::Uuid;

use crate::rules::{
    chat_error_kind, clean_title, is_host, member_name, moderator_pick, normalize_code, track_embed,
};
use crate::state::Rooms;
use crate::types::{RoomError, RoomNoticeKind, RoomSuggestion};

const MAX_SUGGESTION_AGE_MS: i64 = 120_000;
const MAX_SUGGESTIONS: usize = 64;

impl Rooms {
    pub(crate) fn on_chat_messages(&self, batch: &sc_chat::MessagesEvent) {
        let mut to_queue = Vec::new();
        let mut changed = false;
        {
            let mut data = self.data();
            if data.chat.conversation_id != Some(batch.conversation_id) {
                return;
            }
            let Some(room) = data.room.clone() else {
                return;
            };
            let host = is_host(&room, data.self_id.as_deref());
            let now = data.clock.server_time(self.0.clock.now_ms()).round() as i64;
            for message in &batch.messages {
                let MessageBody::System(event) = &message.body else {
                    continue;
                };
                if event.kind != SystemKind::Suggest {
                    continue;
                }
                let Some(track) = &event.track else {
                    continue;
                };
                let id = match message.seq {
                    Some(seq) => format!("{}:{seq}", batch.conversation_id),
                    None => format!("{}:{}", batch.conversation_id, message.client_id),
                };
                let is_mod_pick = moderator_pick(&room, event);
                if !data.suggestions.iter().any(|item| item.id == id) {
                    let actor = event
                        .actor
                        .clone()
                        .unwrap_or_else(|| message.sender.clone());
                    let by_name = member_name(&room, Some(&actor)).map(str::to_owned);
                    let playing = room.playback.track_urn.as_deref() == Some(track.urn.as_str());
                    data.suggestions.push(RoomSuggestion {
                        id: id.clone(),
                        urn: track.urn.clone(),
                        title: track.title.clone(),
                        artist: track.artist.clone(),
                        artwork_url: track.artwork_url.clone(),
                        duration_ms: track.duration_ms,
                        by_id: actor,
                        by_name,
                        at: message.ts,
                        auto_queued: is_mod_pick,
                        queued: is_mod_pick,
                        playing,
                    });
                    if data.suggestions.len() > MAX_SUGGESTIONS {
                        let extra = data.suggestions.len() - MAX_SUGGESTIONS;
                        data.suggestions.drain(0..extra);
                    }
                    changed = true;
                }
                let recent = now - message.ts <= MAX_SUGGESTION_AGE_MS;
                let already_playing =
                    room.playback.track_urn.as_deref() == Some(track.urn.as_str());
                if batch.origin == MessagesOrigin::Sync
                    && host
                    && is_mod_pick
                    && recent
                    && !already_playing
                    && data.auto_queued.insert(id)
                {
                    to_queue.push(track.urn.clone());
                }
            }
        }
        if changed {
            self.publish_all();
        }
        for urn in to_queue {
            let weak = self.downgrade();
            self.0.runtime.spawn(async move {
                if let Some(rooms) = weak.upgrade() {
                    let _ = rooms.queue_suggestion(&urn).await;
                }
            });
        }
    }
    pub async fn moderate(&self, action: RoomModeration) -> Result<(), RoomError> {
        let (chat, code) = self.require_chat_room()?;
        chat.runtime()
            .room_moderate(&code, action)
            .await
            .map_err(|error| self.report_chat_error(&error))
    }

    pub async fn patch_settings(&self, patch: RoomSettingsPatch) -> Result<(), RoomError> {
        let (chat, code) = self.require_chat_room()?;
        chat.runtime()
            .room_settings(&code, patch)
            .await
            .map_err(|error| self.report_chat_error(&error))
    }

    pub async fn rename(&self, title: &str) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            title: Some(clean_title(title)),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_chat_enabled(&self, on: bool) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            chat_enabled: Some(on),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_links(&self, on: bool) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            links: Some(on),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_slow_mode(&self, seconds: u32) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            slow_mode_s: Some(seconds),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_images(&self, policy: RoomImages) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            room_images: Some(policy),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_cover(&self, cover: Option<RoomCover>) -> Result<(), RoomError> {
        self.patch_settings(RoomSettingsPatch {
            cover: Some(cover),
            ..RoomSettingsPatch::default()
        })
        .await
    }

    pub async fn set_backdrop(&self, preset: Option<String>) -> Result<(), RoomError> {
        let (chat, code, conv) = self.require_backdrop_room()?;
        chat.backdrop_set_room(&code, conv, preset)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn backdrop_pick(&self) -> Result<Option<Uuid>, RoomError> {
        let (chat, code, conv) = self.require_backdrop_room()?;
        chat.backdrop_pick_room(&code, conv)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn backdrop_stored(
        &self,
        source: ConvId,
        media_id: Uuid,
    ) -> Result<Option<Uuid>, RoomError> {
        let (chat, code, conv) = self.require_backdrop_room()?;
        chat.backdrop_stored_room(&code, conv, source, media_id)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn backdrop_stop(&self) -> Result<(), RoomError> {
        let (chat, _, conv) = self.require_backdrop_room()?;
        chat.backdrop_stop(conv)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn backdrop_report(
        &self,
        media_id: Uuid,
        reason: ReportReason,
        comment: Option<String>,
    ) -> Result<(), RoomError> {
        let (chat, _, conv) = self.require_backdrop_room()?;
        chat.backdrop_report(conv, media_id, reason, comment)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn preview(&self, raw_code: &str) -> Result<RoomPreview, RoomError> {
        let code = normalize_code(raw_code).ok_or(RoomError::InvalidCode)?;
        let chat = self.0.chat.clone().ok_or(RoomError::Disabled)?;
        chat.runtime()
            .room_preview(&code)
            .await
            .map_err(|error| chat_error_kind(&error))
    }

    pub async fn suggest_track(&self, track: Track) -> Result<(), RoomError> {
        let Some(embed) = track_embed(&track) else {
            self.emit_notice(RoomNoticeKind::Error {
                error: RoomError::Invalid,
            });
            return Err(RoomError::Invalid);
        };
        let (chat, code) = self.require_chat_room()?;
        chat.runtime()
            .room_suggest(&code, embed)
            .await
            .map_err(|error| self.report_chat_error(&error))
    }

    pub async fn queue_suggestion(&self, urn: &str) -> Result<(), RoomError> {
        let turn = {
            let data = self.data();
            let host = data
                .room
                .as_ref()
                .is_some_and(|room| is_host(room, data.self_id.as_deref()));
            if !host {
                return Err(RoomError::Unavailable);
            }
            data.generation
        };
        let track = self.0.api.fetch_track(urn).await.map_err(|_| {
            self.emit_notice(RoomNoticeKind::Error {
                error: RoomError::Generic,
            });
            RoomError::Generic
        })?;
        if !self.is_active_host(turn) {
            return Err(RoomError::Unavailable);
        }
        self.0.player.add(vec![track], Some(QueueOrigin::Added));
        let mut changed = false;
        {
            let mut data = self.data();
            if data.generation != turn {
                return Err(RoomError::Unavailable);
            }
            for item in &mut data.suggestions {
                if item.urn == urn && !item.queued {
                    item.queued = true;
                    changed = true;
                }
            }
        }
        if changed {
            self.publish_all();
        }
        Ok(())
    }

    fn require_chat_room(&self) -> Result<(sc_chat_app::Chat, String), RoomError> {
        let chat = self.0.chat.clone().ok_or(RoomError::Disabled)?;
        let code = self
            .data()
            .room
            .as_ref()
            .map(|room| room.code.clone())
            .ok_or(RoomError::NotMember)?;
        Ok((chat, code))
    }

    fn require_backdrop_room(&self) -> Result<(sc_chat_app::Chat, String, ConvId), RoomError> {
        let chat = self.0.chat.clone().ok_or(RoomError::Disabled)?;
        let data = self.data();
        let room = data.room.as_ref().ok_or(RoomError::NotMember)?;
        let conv = data
            .chat
            .conversation_id
            .or(room.chat_id)
            .ok_or(RoomError::NotReady)?;
        Ok((chat, room.code.clone(), conv))
    }

    fn report_chat_error(&self, error: &ChatError) -> RoomError {
        let kind = chat_error_kind(error);
        self.emit_notice(RoomNoticeKind::Error { error: kind });
        kind
    }
}
