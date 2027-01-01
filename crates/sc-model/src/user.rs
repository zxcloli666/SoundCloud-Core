use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct User {
    #[ts(type = "number")]
    pub id: i64,
    pub urn: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub permalink_url: Option<String>,
    pub verified: Option<bool>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub description: Option<String>,
    pub followers_count: Option<u32>,
    pub followings_count: Option<u32>,
    pub track_count: Option<u32>,
    pub playlist_count: Option<u32>,
    pub public_favorites_count: Option<u32>,
    pub likes_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct UserProfile {
    #[serde(flatten)]
    #[ts(flatten)]
    pub user: User,
    pub permalink: Option<String>,
    pub created_at: Option<String>,
    pub last_modified: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub full_name: Option<String>,
    pub reposts_count: Option<u32>,
    pub plan: Option<String>,
    pub website_title: Option<String>,
    pub website: Option<String>,
    pub comments_count: Option<u32>,
    pub online: Option<bool>,
    #[serde(default)]
    pub is_artist: bool,
    #[serde(default)]
    #[ts(type = "number")]
    pub public_tracks_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct WebProfile {
    #[ts(type = "number")]
    pub id: i64,
    pub kind: String,
    pub service: String,
    pub title: String,
    pub url: String,
    pub username: Option<String>,
}
