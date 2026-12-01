use serde::Deserialize;

use crate::sync_plan::strip_token;
use crate::sync_types::ImportSyncTarget;
use crate::types::{DestinationMode, ImportKind, ImportRequest, ImportRow};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum LegacyRequest {
    YmLikes {
        #[serde(default)]
        token: Option<String>,
    },
    YmPlaylist {
        #[serde(default)]
        token: Option<String>,
        owner: String,
        playlist: String,
    },
    Link {
        url: String,
        #[serde(default)]
        token: Option<String>,
    },
    Text {
        text: String,
    },
}

impl LegacyRequest {
    pub(super) fn into_clean(self) -> ImportRequest {
        let req = match self {
            Self::YmLikes { token } => ImportRequest::YmLikes { token },
            Self::YmPlaylist {
                token,
                owner,
                playlist,
            } => ImportRequest::YmPlaylist {
                token,
                owner,
                playlist,
            },
            Self::Link { url, token } => ImportRequest::Link { url, token },
            Self::Text { text } => ImportRequest::Text { text },
        };
        strip_token(&req)
    }
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(super) enum LegacySyncTarget {
    Likes,
    Playlist { urns: Vec<String> },
}

impl From<LegacySyncTarget> for ImportSyncTarget {
    fn from(value: LegacySyncTarget) -> Self {
        match value {
            LegacySyncTarget::Likes => Self::Likes,
            LegacySyncTarget::Playlist { urns } => Self::Playlist { urns },
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacySyncSource {
    pub request: LegacyRequest,
    pub target: LegacySyncTarget,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacyHistoryEntry {
    pub id: String,
    pub at: u64,
    pub kind: ImportKind,
    pub title: String,
    pub total: usize,
    pub found: usize,
    #[serde(default)]
    pub request: Option<LegacyRequest>,
    #[serde(default)]
    pub playlist_urn: Option<String>,
    #[serde(default)]
    pub sync: Option<LegacySyncSource>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacySyncEntry {
    pub id: String,
    pub title: String,
    pub kind: ImportKind,
    pub request: LegacyRequest,
    pub target: LegacySyncTarget,
    #[serde(default)]
    pub base_title: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub seen: Vec<String>,
    #[serde(default)]
    pub added: Vec<String>,
    #[serde(default)]
    pub latest: Vec<String>,
    #[serde(default)]
    pub removed: Vec<String>,
    #[serde(default)]
    pub last_at: u64,
    #[serde(default)]
    pub next_at: u64,
    #[serde(default)]
    pub fresh: usize,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub failures: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacyPendingCreate {
    pub owner: String,
    pub title: String,
    pub queued_at: u64,
    #[serde(default)]
    pub target_urn: Option<String>,
    #[serde(default)]
    pub gone_at: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacyOwnedPlaylist {
    pub owner: String,
    pub urn: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacyDestination {
    #[serde(default)]
    pub mode: DestinationMode,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub playlist_urn: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LegacySession {
    pub kind: ImportKind,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub rows: Vec<ImportRow>,
    pub destination: LegacyDestination,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub at: u64,
}
