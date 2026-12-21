use sc_chat::{RoomBackdrop, RoomCover, RoomImages};
use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub use crate::view_types::{
    OpenRoomItem, OpenRoomTrack, RoomChatLink, RoomChatState, RoomExit, RoomHandoff, RoomNotice,
    RoomNoticeKind, RoomOpenList, RoomSync, RoomSyncStats,
};

pub const STATE_KEY: &str = "rooms.state";
pub const SYNC_KEY: &str = "rooms.sync";
pub const OPEN_KEY: &str = "rooms.open";
pub const CHAT_KEY: &str = "rooms.chat";
pub const NOTICE_EVENT: &str = "rooms.notice";

pub const FREE_CAPACITY: usize = 10;
pub const FREE_MODS_MAX: usize = 3;
pub const STAR_CAPACITY: usize = 25;
pub const STAR_MODS_MAX: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum RoomPhase {
    #[default]
    Idle,
    Connecting,
    Live,
    Reconnecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomRole {
    Host,
    Guest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum RoomSyncStatus {
    #[default]
    Synced,
    CatchingUp,
    Waiting,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomSyncTone {
    #[default]
    Good,
    Busy,
    Warn,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RoomSyncBadgeKind {
    #[default]
    Synced,
    CatchingUp,
    Reconnecting,
    HostAway,
    Alone,
    Hosting,
    Waiting,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomSyncBadge {
    pub tone: RoomSyncTone,
    pub kind: RoomSyncBadgeKind,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomPlaybackStatus {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomPlaybackView {
    pub status: RoomPlaybackStatus,
    pub track: Option<Track>,
    pub track_urn: Option<String>,
    pub next_track: Option<Track>,
    #[ts(type = "number")]
    pub position_ms: i64,
    #[ts(type = "number")]
    pub at: i64,
    pub rate: f64,
    pub crossfade_sec: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomMemberRole {
    Host,
    Moderator,
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomModAction {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomMemberActions {
    pub kick: bool,
    pub mute: bool,
    pub ban: bool,
    pub moderator: Option<RoomModAction>,
    pub moderators_full: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomMemberView {
    pub user_id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    #[ts(type = "number")]
    pub joined_at: i64,
    pub ready_urn: Option<String>,
    pub ready: bool,
    pub online: bool,
    pub role: RoomMemberRole,
    #[ts(type = "number | null")]
    pub muted_until: Option<i64>,
    pub actions: Option<RoomMemberActions>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomPerks {
    #[serde(alias = "starHost")]
    pub star_host: bool,
    pub capacity: usize,
    #[serde(alias = "modsMax")]
    pub mods_max: usize,
}

impl Default for RoomPerks {
    fn default() -> Self {
        Self {
            star_host: false,
            capacity: FREE_CAPACITY,
            mods_max: FREE_MODS_MAX,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomSeatsState {
    #[default]
    Open,
    Full,
    Over,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomLinkBlock {
    Off,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomSuggestion {
    pub id: String,
    pub urn: String,
    pub title: String,
    pub artist: Option<String>,
    pub artwork_url: Option<String>,
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
    pub by_id: String,
    pub by_name: Option<String>,
    #[ts(type = "number")]
    pub at: i64,
    pub auto_queued: bool,
    pub queued: bool,
    pub playing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RoomError {
    NotFound,
    Closed,
    Full,
    SignIn,
    Banned,
    InvalidCode,
    Muted,
    SlowMode,
    Unavailable,
    NotMember,
    Busy,
    Offline,
    Disabled,
    Invalid,
    StarRequired,
    RequestLimit,
    BackdropCooldown,
    MediaStarRequired,
    BackdropStarRequired,
    MediaUploadsPaused,
    QuotaExceeded,
    MediaMissing,
    NotReady,
    Generic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RoomState {
    pub phase: RoomPhase,
    pub role: Option<RoomRole>,
    pub code: Option<String>,
    pub self_id: Option<String>,
    pub host_id: Option<String>,
    pub public: bool,
    pub title: Option<String>,
    #[ts(type = "number | null")]
    pub created_at: Option<i64>,
    pub members: Vec<RoomMemberView>,
    pub online_count: usize,
    pub moderators: Vec<String>,
    pub banned: Option<Vec<String>>,
    pub chat_enabled: bool,
    pub links: bool,
    pub slow_mode_s: u32,
    pub perks: RoomPerks,
    pub seats_state: RoomSeatsState,
    pub room_images: RoomImages,
    pub cover: Option<RoomCover>,
    pub backdrop: Option<RoomBackdrop>,
    #[ts(type = "number | null")]
    pub backdrop_cooldown_until: Option<i64>,
    pub playback: Option<RoomPlaybackView>,
    pub ends_on_leave: bool,
    pub next_host_name: Option<String>,
    #[ts(type = "number | null")]
    pub muted_until: Option<i64>,
    pub link_block: Option<RoomLinkBlock>,
    pub suggestions: Vec<RoomSuggestion>,
    pub error: Option<RoomError>,
}

impl Default for RoomState {
    fn default() -> Self {
        Self {
            phase: RoomPhase::Idle,
            role: None,
            code: None,
            self_id: None,
            host_id: None,
            public: false,
            title: None,
            created_at: None,
            members: Vec::new(),
            online_count: 0,
            moderators: Vec::new(),
            banned: None,
            chat_enabled: true,
            links: true,
            slow_mode_s: 0,
            perks: RoomPerks::default(),
            seats_state: RoomSeatsState::Open,
            room_images: RoomImages::Members,
            cover: None,
            backdrop: None,
            backdrop_cooldown_until: None,
            playback: None,
            ends_on_leave: false,
            next_host_name: None,
            muted_until: None,
            link_block: None,
            suggestions: Vec::new(),
            error: None,
        }
    }
}
