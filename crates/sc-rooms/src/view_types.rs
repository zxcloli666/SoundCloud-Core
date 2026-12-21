use sc_chat::{ConvId, RoomBackdrop, RoomCover};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::{RoomError, RoomPhase, RoomPlaybackStatus, RoomSyncBadge, RoomSyncStatus};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomSync {
    pub phase: RoomPhase,
    pub status: RoomSyncStatus,
    pub waiting_for: usize,
    pub badge: Option<RoomSyncBadge>,
    pub host_online: bool,
    pub online_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomSyncStats {
    #[ts(type = "number")]
    pub clock_offset_ms: i64,
    #[ts(type = "number")]
    pub one_way_ms: u64,
    #[ts(type = "number")]
    pub drift_ms: i64,
    pub nudging: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct OpenRoomTrack {
    pub title: String,
    pub artist: Option<String>,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct OpenRoomItem {
    pub host_id: String,
    pub title: Option<String>,
    pub host_name: String,
    pub host_avatar_url: Option<String>,
    pub status: RoomPlaybackStatus,
    pub track: Option<OpenRoomTrack>,
    pub listeners: usize,
    pub capacity: usize,
    pub full: bool,
    pub star_host: bool,
    pub cover: Option<RoomCover>,
    pub backdrop: Option<RoomBackdrop>,
    #[ts(type = "number")]
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomOpenList {
    pub available: bool,
    pub rooms: Vec<OpenRoomItem>,
    pub loaded: bool,
    pub loading: bool,
    pub failed: bool,
    pub watching: bool,
    pub error: Option<RoomError>,
}

impl Default for RoomOpenList {
    fn default() -> Self {
        Self {
            available: true,
            rooms: Vec::new(),
            loaded: false,
            loading: false,
            failed: false,
            watching: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomChatLink {
    #[default]
    Idle,
    Opening,
    Open,
    Off,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomExit {
    Ended,
    Kicked,
    Evicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomHandoff {
    pub host_id: String,
    pub name: String,
    pub mine: bool,
    #[ts(type = "number")]
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomChatState {
    pub code: Option<String>,
    pub conversation_id: Option<ConvId>,
    pub link: RoomChatLink,
    pub exit: Option<RoomExit>,
    pub purged: bool,
    pub shows_thread: bool,
    pub handoff: Option<RoomHandoff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum RoomNoticeKind {
    MemberJoined { name: String },
    MemberLeft { name: String },
    HostLeads { host: String },
    YouLead,
    RoomEnded { had_chat: bool },
    Kicked,
    Evicted,
    Error { error: RoomError },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomNotice {
    pub kind: RoomNoticeKind,
    pub text: String,
    pub detail: Option<String>,
}
