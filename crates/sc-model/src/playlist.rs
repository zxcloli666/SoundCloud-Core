use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Track, User};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlaylistKind {
    Playlist,
    Album,
    Ep,
    Single,
    Compilation,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct Playlist {
    pub kind: Option<PlaylistKind>,
    #[ts(type = "number")]
    pub id: i64,
    pub urn: String,
    pub title: String,
    pub permalink_url: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub duration: u32,
    pub artwork_url: Option<String>,
    pub genre: Option<String>,
    pub tag_list: Option<String>,
    #[serde(default)]
    pub track_count: u32,
    pub likes_count: Option<u32>,
    pub repost_count: Option<u32>,
    pub release_year: Option<u32>,
    pub release_date: Option<String>,
    pub label_name: Option<String>,
    pub created_at: Option<String>,
    pub last_modified: Option<String>,
    pub sharing: Option<String>,
    pub playlist_type: Option<String>,
    pub user_favorite: Option<bool>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    pub user: User,
}
