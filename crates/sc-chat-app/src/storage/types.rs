use std::collections::BTreeSet;

use sc_chat::api::wire::{ConversationUsage, MyMedia, MyMediaStatus};
use sc_chat::{ChatError, ConvId, MediaKind, Millis, MineOrder};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::conv::media_src;

use super::undo::Undo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatStoredState {
    Uploaded,
    Attached,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatStored {
    pub id: Uuid,
    pub kind: MediaKind,
    pub conv: ConvId,
    pub thumb: String,
    pub placeholder: Option<String>,
    pub bytes: u64,
    pub state: ChatStoredState,
    pub chats: u32,
    pub at: Millis,
    pub known: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatStorageConv {
    pub id: ConvId,
    pub bytes: u64,
    pub files: u32,
    pub gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatStorageOutcome {
    Restored { restored: u32, missed: u32 },
    Quota { used: u64, quota: u64 },
    Failed { error: ChatError },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatStorage {
    pub open: bool,
    pub loading: bool,
    pub more_loading: bool,
    pub usage_loaded: bool,
    pub items_loaded: bool,
    pub used: u64,
    pub reserved: u64,
    pub quota: u64,
    pub files: u32,
    pub star: bool,
    pub restore_window_s: u32,
    pub conversations: Vec<ChatStorageConv>,
    pub order: MineOrder,
    pub conv: Option<ConvId>,
    pub items: Vec<ChatStored>,
    pub more: bool,
    pub selected: Vec<Uuid>,
    pub deleting: bool,
    pub restoring: bool,
    pub undo_started_at: Option<Millis>,
    pub undo_until: Option<Millis>,
    pub undo_count: u32,
    pub undo_bytes: u64,
    pub undo_all: bool,
    pub undo_error: Option<ChatError>,
    pub undo_quota_used: Option<u64>,
    pub undo_quota_limit: Option<u64>,
    pub undo_outcome: Option<ChatStorageOutcome>,
    pub cache_bytes: u64,
    pub cache_loading: bool,
    pub cache_clearing: bool,
    pub cache_freed: Option<u64>,
    pub cache_error: Option<ChatError>,
    pub usage_error: Option<ChatError>,
    pub items_error: Option<ChatError>,
    pub delete_error: Option<ChatError>,
    pub error: Option<ChatError>,
}

#[derive(Debug, Default)]
pub(crate) struct Shelf {
    pub(crate) view: ChatStorage,
    pub(crate) cursor: Option<String>,
    pub(crate) selected: BTreeSet<Uuid>,
    pub(crate) undo: Option<Undo>,
    pub(crate) turn: u64,
    pub(crate) outcome_turn: u64,
}

pub(crate) fn stored(item: MyMedia, known: bool) -> ChatStored {
    let variant = match item.kind {
        MediaKind::Image => "thumb",
        _ => "image",
    };
    ChatStored {
        id: item.id,
        kind: item.kind,
        conv: item.conversation_id,
        thumb: media_src(item.id, variant),
        placeholder: known.then(|| media_src(item.id, "placeholder")),
        bytes: item.bytes,
        state: match item.status {
            MyMediaStatus::Uploaded => ChatStoredState::Uploaded,
            MyMediaStatus::Attached => ChatStoredState::Attached,
            MyMediaStatus::Lost => ChatStoredState::Lost,
        },
        chats: item.chats,
        at: item.created_at,
        known,
    }
}

pub(crate) fn conv_usage(row: ConversationUsage) -> ChatStorageConv {
    ChatStorageConv {
        id: row.conversation_id,
        bytes: row.bytes,
        files: row.files,
        gone: row.gone,
    }
}
