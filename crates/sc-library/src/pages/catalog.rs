use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::kinds::AlbumKind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct CatalogAlbum {
    pub id: String,
    pub title: String,
    #[serde(alias = "type")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct CatalogAlbumArtist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CatalogTag {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct YearBucket {
    pub year: i32,
    #[serde(default)]
    pub items: Vec<CatalogAlbum>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct AlbumFeedShelf {
    #[serde(default)]
    pub items: Vec<CatalogAlbum>,
    #[serde(default)]
    pub window_days: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpotlightItem {
    Artist { artist: CatalogArtist },
    Album { album: CatalogAlbum },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn discover_chart_response_roundtrips_all_snake_case_fields() {
        let raw = json!({
            "window": "7d",
            "computed_at": "2026-12-21T00:00:00Z",
            "items": [{
                "rank": 1,
                "prev_rank": 4,
                "unique_listeners": 312,
                "capped_plays": 980,
                "track": { "id": 42 }
            }]
        });
        let parsed: DiscoverChartResponse = serde_json::from_value(raw).unwrap();
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["computed_at"], "2026-12-21T00:00:00Z");
        assert_eq!(serialized["items"][0]["prev_rank"], 4);
        assert_eq!(serialized["items"][0]["unique_listeners"], 312);
        assert_eq!(serialized["items"][0]["capped_plays"], 980);
        assert!(serialized.get("computedAt").is_none());
        let roundtrip: DiscoverChartResponse = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, parsed);
    }

    #[test]
    fn catalog_album_and_feed_roundtrip_snake_case() {
        let raw = json!({
            "personalized": true,
            "today": { "window_days": 1, "items": [] },
            "week": { "window_days": 7, "items": [] },
            "for_you": {
                "window_days": 30,
                "items": [{
                    "id": "al-1",
                    "title": "Night Drive",
                    "type": "album",
                    "release_year": 2026,
                    "cover_url": "https://img/al.jpg",
                    "primary_artist": { "id": "a-1", "name": "Mira", "avatar_url": "https://img/a.jpg" },
                    "track_count": 9,
                    "total_duration_ms": 1800000
                }]
            }
        });
        let parsed: AlbumFeedPage = serde_json::from_value(raw).unwrap();
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["for_you"]["window_days"], 30);
        assert_eq!(serialized["for_you"]["items"][0]["kind"], "album");
        assert_eq!(serialized["for_you"]["items"][0]["track_count"], 9);
        let roundtrip: AlbumFeedPage = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, parsed);
    }
}
