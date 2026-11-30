use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct EnrichmentArtist {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub sc_user_id: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct EnrichmentParticipant {
    pub artist: EnrichmentArtist,
    pub role: String,
    #[serde(default)]
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct EnrichmentAlbum {
    pub id: String,
    pub title: String,
    pub year: Option<u32>,
    pub cover_url: Option<String>,
    #[serde(rename = "type", default)]
    #[ts(rename = "type")]
    pub kind: String,
    pub primary_artist: Option<EnrichmentArtist>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TrackAvailability {
    #[default]
    Indexed,
    Wanted,
    NotFound,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct TrackEnrichment {
    #[serde(default)]
    pub state: String,
    pub source: Option<String>,
    pub confidence: Option<f64>,
    #[serde(default)]
    pub upload_kind: String,
    pub availability: Option<TrackAvailability>,
    pub primary_artist: Option<EnrichmentArtist>,
    pub participants: Option<Vec<EnrichmentParticipant>>,
    pub album: Option<EnrichmentAlbum>,
    pub release_year: Option<u32>,
    pub release_date: Option<String>,
    pub release_source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StorageState {
    Pending,
    Ok,
    Failed,
    Missing,
    TooLong,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StorageQuality {
    Sq,
    Hq,
    Uq,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum IndexState {
    Pending,
    Indexed,
    Failed,
    TooLong,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EnrichState {
    Pending,
    Done,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct TrackScdMeta {
    pub storage_state: StorageState,
    pub storage_quality: Option<StorageQuality>,
    pub index_state: IndexState,
    pub enrich_state: EnrichState,
}
