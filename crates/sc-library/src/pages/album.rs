use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct Album {
    pub id: String,
    pub title: String,
    #[serde(rename(serialize = "kind", deserialize = "type"), default)]
    #[ts(rename = "kind")]
    pub kind: String,
    #[serde(default)]
    pub release_year: Option<u32>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub sc_playlist_urn: Option<String>,
    #[serde(default)]
    pub primary_artist: Option<AlbumArtist>,
    #[serde(default)]
    pub artists: Vec<AlbumArtist>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct AlbumArtist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}
