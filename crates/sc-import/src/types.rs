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
#[serde(rename_all = "camelCase")]
pub struct ImportDestination {
    pub mode: DestinationMode,
    pub name: String,
    pub playlist_urn: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportDestinationPatch {
    #[serde(default)]
    #[ts(optional)]
    pub mode: Option<DestinationMode>,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub playlist_urn: Option<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub stage: ImportStage,
    pub title: String,
    pub total: usize,
    pub current: usize,
    pub found: usize,
    pub not_found: usize,
    pub errors: usize,
    pub partial: bool,
}

impl ImportProgress {
    pub fn reading() -> Self {
        Self {
            stage: ImportStage::Reading,
            title: String::new(),
            total: 0,
            current: 0,
            found: 0,
            not_found: 0,
            errors: 0,
            partial: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportRow {
    pub position: usize,
    pub artist: String,
    pub title: String,
    pub urn: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportRowChunk {
    pub index: usize,
    pub rows: Vec<ImportRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlaylist {
    pub urn: String,
    pub title: String,
    pub track_count: u32,
    pub artwork_url: Option<String>,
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
#[serde(rename_all = "camelCase")]
pub struct ImportPendingCreate {
    pub title: String,
    pub target_urn: Option<String>,
    pub state: CreateState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub playlist: Option<ImportPlaylist>,
    pub playlist_urns: Vec<String>,
    pub mode: DestinationMode,
    pub count: usize,
    pub pending_state: Option<ImportPendingState>,
    pub pending_creates: Vec<ImportPendingCreate>,
    #[ts(type = "number")]
    pub saved_at: u64,
    pub history_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportPrefill {
    pub tab: ImportTab,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportState {
    pub phase: ImportPhase,
    pub stage: Option<ImportStage>,
    pub kind: Option<ImportKind>,
    pub title: String,
    pub progress: Option<ImportProgress>,
    #[ts(type = "number")]
    pub started_at: u64,
    pub chunk_count: usize,
    pub row_count: usize,
    pub found_count: usize,
    pub missed_count: usize,
    pub destination: ImportDestination,
    pub save_done: usize,
    pub save_total: usize,
    pub result: Option<ImportResult>,
    pub failure: Option<ImportFailure>,
    pub dialog_open: bool,
    pub prefill: Option<ImportPrefill>,
    pub dropping: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct YmPlaylistInfo {
    pub kind: String,
    pub title: String,
    pub track_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct YmLibrary {
    pub owner: String,
    pub playlists: Vec<YmPlaylistInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TextPreview {
    pub count: usize,
    pub vk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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
