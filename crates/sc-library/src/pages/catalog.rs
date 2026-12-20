use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::kinds::AlbumKind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct CatalogArtist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub track_count_primary: u32,
    #[serde(default)]
    pub track_count_featured: u32,
    #[serde(default)]
    pub album_count: u32,
    #[serde(default)]
    pub monthly_listeners: u64,
    #[serde(default)]
    pub trending: f64,
    #[serde(default)]
    pub popularity: f64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub aura_id: Option<String>,
    #[serde(default)]
    pub custom_hex: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct CatalogAlbum {
    pub id: String,
    pub title: String,
    #[serde(rename(deserialize = "type"))]
    pub kind: AlbumKind,
    #[serde(default)]
    pub release_year: Option<i32>,
    #[serde(default)]
    pub release_month: Option<u8>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub confidence: f64,
    pub primary_artist: CatalogAlbumArtist,
    #[serde(default)]
    pub track_count: u32,
    #[serde(default)]
    pub total_duration_ms: u64,
    #[serde(default)]
    pub popularity: f64,
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct CatalogAlbumArtist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CatalogTag {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct YearBucket {
    pub year: i32,
    #[serde(default)]
    pub items: Vec<CatalogAlbum>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct AlbumFeedShelf {
    #[serde(default)]
    pub items: Vec<CatalogAlbum>,
    #[serde(default)]
    pub window_days: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase")]
pub struct AlbumFeedPage {
    #[serde(default)]
    pub personalized: bool,
    #[serde(default)]
    pub today: AlbumFeedShelf,
    #[serde(default)]
    pub week: AlbumFeedShelf,
    #[serde(default)]
    pub for_you: AlbumFeedShelf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SpotlightItem {
    Artist { artist: CatalogArtist },
    Album { album: CatalogAlbum },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase")]
pub struct DiscoverSummary {
    #[serde(default)]
    pub artists_count: u64,
    #[serde(default)]
    pub albums_count: u64,
    #[serde(default)]
    pub fresh_count: u64,
    #[serde(default)]
    pub fresh_window_days: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct DiscoverChartItem {
    pub rank: u16,
    #[serde(default)]
    pub prev_rank: Option<u16>,
    #[serde(default)]
    pub unique_listeners: u32,
    #[serde(default)]
    pub capped_plays: u32,
    #[ts(type = "unknown")]
    pub track: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct DiscoverChartResponse {
    pub window: String,
    #[serde(default)]
    pub computed_at: Option<String>,
    #[serde(default)]
    pub items: Vec<DiscoverChartItem>,
}

#[derive(Deserialize)]
pub(crate) struct Buckets {
    #[serde(default)]
    pub buckets: Vec<YearBucket>,
}

#[derive(Deserialize)]
pub(crate) struct Listed<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
}
