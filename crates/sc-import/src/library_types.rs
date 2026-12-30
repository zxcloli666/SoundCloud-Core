use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct YmPlaylistInfo {
    pub kind: String,
    pub title: String,
    #[serde(alias = "trackCount")]
    pub track_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct YmLibrary {
    pub owner: String,
    pub playlists: Vec<YmPlaylistInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SpotifyPlaylistInfo {
    pub id: String,
    pub title: String,
    #[serde(alias = "trackCount")]
    pub track_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SpotifyLibrary {
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    pub playlists: Vec<SpotifyPlaylistInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct VkPlaylistInfo {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    #[serde(alias = "ownerId")]
    pub owner_id: i64,
    pub title: String,
    #[serde(alias = "trackCount")]
    pub track_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[serde(alias = "accessKey")]
    pub access_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct VkLibrary {
    #[ts(type = "number")]
    #[serde(alias = "ownerId")]
    pub owner_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    pub playlists: Vec<VkPlaylistInfo>,
}
