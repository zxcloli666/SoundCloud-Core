use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{TrackEnrichment, TrackScdMeta, User};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Sharing {
    Public,
    Private,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Playable,
    Preview,
    Blocked,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct PublisherMetadata {
    pub isrc: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct TrackVideo {
    pub kind: String,
    pub url: String,
    pub offset_ms: i64,
    pub r#loop: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct TrackHighlight {
    pub start_ms: u32,
    pub length_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct Track {
    #[ts(type = "number")]
    pub id: i64,
    pub urn: String,
    pub title: String,
    #[serde(default)]
    pub duration: u32,
    pub full_duration: Option<u32>,
    pub artwork_url: Option<String>,
    pub permalink_url: Option<String>,
    pub waveform_url: Option<String>,
    pub genre: Option<String>,
    pub tag_list: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub release_year: Option<u32>,
    pub release_date: Option<String>,
    pub created_at: Option<String>,
    pub last_modified: Option<String>,
    pub sharing: Option<Sharing>,
    pub comment_count: Option<u32>,
    pub playback_count: Option<u32>,
    pub likes_count: Option<u32>,
    pub favoritings_count: Option<u32>,
    pub reposts_count: Option<u32>,
    pub user_favorite: Option<bool>,
    pub user_superlike: Option<bool>,
    pub access: Option<Access>,
    pub policy: Option<String>,
    pub publisher_metadata: Option<PublisherMetadata>,
    pub user: User,
    pub enrichment: Option<TrackEnrichment>,
    pub highlight: Option<TrackHighlight>,
    pub videos: Option<Vec<TrackVideo>>,
    #[serde(rename = "_scd_meta")]
    #[ts(rename = "_scd_meta")]
    pub scd_meta: Option<TrackScdMeta>,
}

impl Track {
    pub fn is_locked(&self) -> bool {
        matches!(self.access, Some(Access::Preview | Access::Blocked))
            || matches!(self.policy.as_deref(), Some("SNIP" | "BLOCK"))
    }
}
