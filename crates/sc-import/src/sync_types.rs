use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::failure::ImportFailureCode;
use crate::types::{DestinationMode, ImportKind, ImportRequest};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ImportSyncTarget {
    Likes,
    Playlist { urns: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportSyncSource {
    pub request: ImportRequest,
    pub target: ImportSyncTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportHistoryEntry {
    pub id: String,
    #[ts(type = "number")]
    pub at: u64,
    pub kind: ImportKind,
    pub title: String,
    pub total: usize,
    pub found: usize,
    pub request: Option<ImportRequest>,
    #[serde(alias = "playlistUrn")]
    pub playlist_urn: Option<String>,
    pub sync: Option<ImportSyncSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportSyncEntry {
    pub id: String,
    pub title: String,
    pub kind: ImportKind,
    pub target: ImportSyncTarget,
    pub enabled: bool,
    #[ts(type = "number")]
    pub last_at: u64,
    #[ts(type = "number")]
    pub next_at: u64,
    pub fresh: usize,
    pub error: Option<ImportFailureCode>,
    pub failures: u32,
    pub needs_reconnect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ImportSyncState {
    pub entries: Vec<ImportSyncEntry>,
    pub running: Option<String>,
    pub enabling: Option<String>,
    pub ym_connected: bool,
    pub premium: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportNotice {
    Saved {
        mode: DestinationMode,
        count: usize,
        playlist_urn: Option<String>,
        playlist_title: Option<String>,
    },
    SyncAdded {
        id: String,
        title: String,
        count: usize,
    },
    ListFileError {
        code: ImportFailureCode,
    },
}
