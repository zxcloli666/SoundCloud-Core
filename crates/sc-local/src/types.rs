use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LocalTrackItem {
    pub id: String,
    pub urn: String,
    pub track: Track,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
    #[ts(type = "number")]
    pub bytes: u64,
    #[ts(type = "number")]
    pub modified_at: u64,
    #[ts(type = "number")]
    pub added_at: u64,
    pub format: String,
    pub file_name: String,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalPlaylistItem {
    pub id: String,
    pub title: String,
    pub track_ids: Vec<String>,
    pub track_urns: Vec<String>,
    pub track_count: usize,
    pub covers: Vec<String>,
    #[ts(type = "number")]
    pub created_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalFolder {
    pub id: String,
    pub label: String,
    pub track_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalLibraryView {
    pub count: usize,
    pub playable_count: usize,
    pub missing_count: usize,
    #[ts(type = "number")]
    pub total_bytes: u64,
    pub folders: Vec<LocalFolder>,
    pub playlist_ids: Vec<String>,
    pub rail_urns: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalSort {
    #[default]
    Custom,
    Recent,
    Title,
    Artist,
    Duration,
    Size,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalFilter {
    #[default]
    All,
    Available,
    Missing,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LocalViewState {
    pub query: String,
    pub sort: LocalSort,
    pub filter: LocalFilter,
    pub playlist_id: Option<String>,
    pub selected_urns: Vec<String>,
    pub items: Vec<String>,
    pub playable_urns: Vec<String>,
    pub sortable: bool,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalSkipReason {
    Unsupported,
    Hidden,
    Duplicate,
    Excluded,
    Limit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalImportSkip {
    pub name: String,
    pub reason: LocalSkipReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalFailReason {
    Unreadable,
    Corrupt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalImportFailure {
    pub name: String,
    pub reason: LocalFailReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalScanProgress {
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalImportOutcome {
    Added,
    #[serde(alias = "nothingNew")]
    NothingNew,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalImportResult {
    #[ts(type = "number")]
    pub seq: u64,
    pub outcome: LocalImportOutcome,
    #[serde(alias = "addedIds")]
    pub added_ids: Vec<String>,
    #[serde(alias = "addedUrns")]
    pub added_urns: Vec<String>,
    pub skipped: Vec<LocalImportSkip>,
    #[serde(alias = "skippedTotal")]
    pub skipped_total: usize,
    pub failed: Vec<LocalImportFailure>,
    #[serde(alias = "failedTotal")]
    pub failed_total: usize,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LocalImportState {
    pub scanning: Option<LocalScanProgress>,
    pub dragging: Option<usize>,
    pub last: Option<LocalImportResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LocalPlaylistAddResult {
    pub added: usize,
    pub already: usize,
    pub message: String,
}
