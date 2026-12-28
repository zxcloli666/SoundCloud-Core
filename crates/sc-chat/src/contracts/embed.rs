use serde::{Deserialize, Serialize};

use super::ids::{Millis, Seq, UserId};

pub const EMBED_BYTES_MAX: usize = 3 * 1024;
pub const EMBED_ARTWORK_HOST_SUFFIX: &str = ".sndcdn.com";
pub const EMBED_STORAGE_HOSTS: [&str; 2] = ["storage.scnative.dev", "storage-star.scnative.dev"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum EmbedKind {
    Track,
    Playlist,
    User,
    RoomInvite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EmbedTrack {
    pub urn: String,
    pub title: String,
    pub artist: String,
    #[serde(alias = "durationMs")]
    pub duration_ms: u64,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct RoomInvite {
    pub code: String,
    pub title: Option<String>,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Embed {
    pub kind: EmbedKind,
    pub urn: String,
    pub permalink: String,
    #[serde(alias = "secretToken")]
    pub secret_token: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(alias = "durationMs")]
    pub duration_ms: Option<u64>,
    #[serde(alias = "atMs")]
    pub at_ms: Option<u64>,
    pub tracks: Vec<EmbedTrack>,
    pub room: Option<RoomInvite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EmbedsQuery {
    pub kinds: Vec<EmbedKind>,
    pub before: Option<Seq>,
    #[serde(default)]
    #[serde(alias = "beforePosition")]
    pub before_position: Option<u32>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EmbedHit {
    pub seq: Seq,
    #[serde(default)]
    pub position: u32,
    pub ts: Millis,
    pub sender: UserId,
    pub embed: Embed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EmbedPage {
    pub items: Vec<EmbedHit>,
    pub more: bool,
}
