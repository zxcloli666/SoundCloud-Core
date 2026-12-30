use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::edits::{PlaylistPlace, TrackDetails, Visibility};
use crate::sort::LibraryArrangeMode;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistCreate {
    pub title: String,
    #[serde(default)]
    #[ts(optional)]
    pub sharing: Option<Visibility>,
    #[serde(default)]
    #[ts(optional)]
    pub tracks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistTrack {
    pub playlist: String,
    pub track: String,
    #[serde(default)]
    #[ts(optional)]
    pub place: Option<PlaylistPlace>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistTracks {
    pub playlist: String,
    pub tracks: Vec<String>,
    #[serde(default)]
    #[ts(optional)]
    pub place: Option<PlaylistPlace>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistOrder {
    pub playlist: String,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistMove {
    pub playlist: String,
    pub from: usize,
    pub to: usize,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryDropCopies {
    pub playlist: String,
    pub indices: Vec<usize>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistArrange {
    pub playlist: String,
    pub mode: LibraryArrangeMode,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlaylistDetails {
    pub playlist: String,
    pub title: String,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySharing {
    pub urn: String,
    pub sharing: Visibility,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryCover {
    pub playlist: String,
    pub image: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryTrackDetails {
    pub urn: String,
    pub details: TrackDetails,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryText {
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryComment {
    pub track: String,
    pub body: String,
    #[serde(default)]
    #[ts(optional)]
    pub timestamp: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryCommentDelete {
    pub track: String,
    pub comment: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryCommentUndo {
    pub comment: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryAura {
    pub aura_id: String,
    #[serde(default)]
    #[ts(optional)]
    pub custom_hex: Option<String>,
}
