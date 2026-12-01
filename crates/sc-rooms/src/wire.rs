use sc_chat::{RoomBackdrop, RoomCover, RoomImages};
use sc_model::Track;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::types::{RoomPerks, RoomPlaybackStatus};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireMember {
    pub user_id: String,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub joined_at: i64,
    #[serde(default)]
    pub ready_urn: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireMute {
    pub user_id: String,
    pub until_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlayback {
    #[serde(default, deserialize_with = "de_playback_status")]
    pub status: RoomPlaybackStatus,
    #[serde(default)]
    pub track: Option<Track>,
    #[serde(default)]
    pub track_urn: Option<String>,
    #[serde(default)]
    pub next_track: Option<Track>,
    #[serde(default)]
    pub position_ms: i64,
    #[serde(default)]
    pub at: i64,
    #[serde(default = "default_rate")]
    pub rate: f64,
    #[serde(default)]
    pub crossfade_sec: u32,
}

impl Default for WirePlayback {
    fn default() -> Self {
        Self {
            status: RoomPlaybackStatus::Idle,
            track: None,
            track_urn: None,
            next_track: None,
            position_ms: 0,
            at: 0,
            rate: 1.0,
            crossfade_sec: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireRoomView {
    pub code: String,
    pub host_id: String,
    pub version: u64,
    pub created_at: i64,
    #[serde(default)]
    pub members: Vec<WireMember>,
    #[serde(default)]
    pub playback: WirePlayback,
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub chat_id: Option<Uuid>,
    #[serde(default = "default_on")]
    pub chat_enabled: bool,
    #[serde(default)]
    pub moderators: Vec<String>,
    #[serde(default)]
    pub muted: Vec<WireMute>,
    #[serde(default)]
    pub slow_mode_s: u32,
    #[serde(default = "default_on")]
    pub links: bool,
    #[serde(default)]
    pub perks: RoomPerks,
    #[serde(default, deserialize_with = "de_opt_lenient")]
    pub cover: Option<RoomCover>,
    #[serde(default, deserialize_with = "de_opt_lenient")]
    pub room_images: Option<RoomImages>,
    #[serde(default, deserialize_with = "de_opt_lenient")]
    pub backdrop: Option<RoomBackdrop>,
    #[serde(default)]
    pub backdrop_cooldown_until: Option<i64>,
    #[serde(default)]
    pub banned: Option<Vec<String>>,
    #[serde(default)]
    pub online: Vec<String>,
    #[serde(default)]
    pub server_now: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOpenTrack {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOpenRoom {
    pub host_id: String,
    #[serde(default)]
    pub title: Option<String>,
    pub host_name: String,
    #[serde(default)]
    pub host_avatar_url: Option<String>,
    #[serde(default, deserialize_with = "de_playback_status")]
    pub status: RoomPlaybackStatus,
    #[serde(default)]
    pub track: Option<WireOpenTrack>,
    pub listeners: usize,
    pub capacity: usize,
    pub full: bool,
    #[serde(default)]
    pub star_host: bool,
    #[serde(default, deserialize_with = "de_opt_lenient")]
    pub cover: Option<RoomCover>,
    #[serde(default, deserialize_with = "de_opt_lenient")]
    pub backdrop: Option<RoomBackdrop>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WireOpenPage {
    #[serde(default)]
    pub collection: Vec<WireOpenRoom>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireProfile {
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireCreateBody {
    pub name: String,
    pub avatar_url: Option<String>,
    pub public: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireVisibilityBody {
    pub public: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WireReadyBody {
    pub track_urn: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePlaybackUpdate {
    pub status: RoomPlaybackStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<Track>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_urn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_track: Option<Track>,
    pub position_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_ms: Option<i64>,
    pub rate: f64,
    pub crossfade_sec: u32,
}

fn default_rate() -> f64 {
    1.0
}

fn default_on() -> bool {
    true
}

fn de_playback_status<'de, D>(deserializer: D) -> Result<RoomPlaybackStatus, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Value>::deserialize(deserializer)?;
    Ok(raw
        .and_then(|value| serde_json::from_value::<RoomPlaybackStatus>(value).ok())
        .unwrap_or(RoomPlaybackStatus::Idle))
}

fn de_opt_lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: for<'a> Deserialize<'a>,
{
    let raw = Option::<Value>::deserialize(deserializer)?;
    Ok(raw.and_then(|value| serde_json::from_value::<T>(value).ok()))
}
