use std::fmt;

use sc_library::CreateState;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::failure::ImportFailure;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportPhase {
    #[default]
    Idle,
    Running,
    Stopping,
    Review,
    Saving,
    Done,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportStage {
    Reading,
    Matching,
    Review,
    Saving,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportSourceKind {
    Spotify,
    Yandex,
    Youtube,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    YmLikes,
    YmPlaylist,
    Spotify,
    Youtube,
    Yandex,
    Text,
}

impl From<ImportSourceKind> for ImportKind {
    fn from(source: ImportSourceKind) -> Self {
        match source {
            ImportSourceKind::Spotify => Self::Spotify,
            ImportSourceKind::Yandex => Self::Yandex,
            ImportSourceKind::Youtube => Self::Youtube,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportTab {
    Yandex,
    Link,
    Text,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DestinationMode {
    #[default]
    Create,
    Likes,
    Existing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportDestination {
    pub mode: DestinationMode,
    pub name: String,
    #[serde(alias = "playlistUrn")]
    pub playlist_urn: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportDestinationPatch {
    #[serde(default)]
    #[ts(optional)]
    pub mode: Option<DestinationMode>,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    #[serde(alias = "playlistUrn")]
    pub playlist_urn: Option<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportProgress {
    pub stage: ImportStage,
    pub title: String,
    pub total: usize,
    pub current: usize,
    pub found: usize,
    #[serde(alias = "notFound")]
    pub not_found: usize,
    pub errors: usize,
    pub partial: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    #[serde(alias = "etaMs")]
    pub eta_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportRow {
    pub position: usize,
    pub artist: String,
    pub title: String,
    #[serde(default)]
    #[serde(alias = "finderQuery")]
    pub finder_query: String,
    pub urn: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportRowChunk {
    pub index: usize,
    pub rows: Vec<ImportRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportPlaylist {
    pub urn: String,
    pub title: String,
    #[serde(alias = "trackCount")]
    pub track_count: u32,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(alias = "permalinkUrl")]
    pub permalink_url: String,
    pub username: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportPendingState {
    Queued,
    Delayed,
    Failed,
    Relogin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportPendingCreate {
    pub title: String,
    #[serde(alias = "targetUrn")]
    pub target_urn: Option<String>,
    pub state: CreateState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportResult {
    pub playlist: Option<ImportPlaylist>,
    #[serde(alias = "playlistUrns")]
    pub playlist_urns: Vec<String>,
    pub mode: DestinationMode,
    pub count: usize,
    #[serde(alias = "pendingState")]
    pub pending_state: Option<ImportPendingState>,
    #[serde(alias = "pendingCreates")]
    pub pending_creates: Vec<ImportPendingCreate>,
    #[ts(type = "number")]
    #[serde(alias = "savedAt")]
    pub saved_at: u64,
    #[serde(alias = "historyId")]
    pub history_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportPrefill {
    pub tab: ImportTab,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportState {
    pub phase: ImportPhase,
    pub stage: Option<ImportStage>,
    pub kind: Option<ImportKind>,
    pub title: String,
    pub progress: Option<ImportProgress>,
    #[ts(type = "number")]
    #[serde(alias = "startedAt")]
    pub started_at: u64,
    #[serde(alias = "chunkCount")]
    pub chunk_count: usize,
    #[serde(alias = "rowCount")]
    pub row_count: usize,
    #[serde(alias = "foundCount")]
    pub found_count: usize,
    #[serde(alias = "missedCount")]
    pub missed_count: usize,
    #[serde(alias = "firstMatchedUrn")]
    pub first_matched_urn: Option<String>,
    pub destination: ImportDestination,
    #[serde(alias = "saveDone")]
    pub save_done: usize,
    #[serde(alias = "saveTotal")]
    pub save_total: usize,
    pub result: Option<ImportResult>,
    pub failure: Option<ImportFailure>,
    #[serde(alias = "dialogOpen")]
    pub dialog_open: bool,
    pub prefill: Option<ImportPrefill>,
    pub dropping: bool,
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TextPreview {
    pub count: usize,
    pub vk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportFilePreview {
    pub text: String,
    pub preview: TextPreview,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportRequest {
    YmLikes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    YmPlaylist {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
        owner: String,
        playlist: String,
    },
    Link {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    Text {
        text: String,
    },
}

impl fmt::Debug for ImportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::YmLikes { token } => f
                .debug_struct("YmLikes")
                .field("has_token", &token.is_some())
                .finish(),
            Self::YmPlaylist {
                token,
                owner,
                playlist,
            } => f
                .debug_struct("YmPlaylist")
                .field("has_token", &token.is_some())
                .field("owner", owner)
                .field("playlist", playlist)
                .finish(),
            Self::Link { url, token } => f
                .debug_struct("Link")
                .field("url", url)
                .field("has_token", &token.is_some())
                .finish(),
            Self::Text { text } => f.debug_struct("Text").field("len", &text.len()).finish(),
        }
    }
}
