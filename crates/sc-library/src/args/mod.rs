mod discovery;
mod edits;
mod files;

pub use discovery::{
    LibraryFilter, LibraryGenreAura, LibraryMomentLeave, LibraryMomentListenFull, LibraryPlayAlbum,
    LibraryPlayCluster, LibraryPlayGenreShelf, LibraryRandom, LibraryResolve, LibrarySearchFrom,
    LibrarySearchPrefs, LibrarySearchQuery, LibraryStation, LibraryType,
};
pub use edits::{
    LibraryAura, LibraryComment, LibraryCommentDelete, LibraryCommentUndo, LibraryCover,
    LibraryDropCopies, LibraryPlaylistArrange, LibraryPlaylistCreate, LibraryPlaylistDetails,
    LibraryPlaylistMove, LibraryPlaylistOrder, LibraryPlaylistTrack, LibraryPlaylistTracks,
    LibrarySharing, LibraryText, LibraryTrackDetails,
};
pub use files::{
    LibraryExportCachedPick, LibraryExportPick, LibraryExportTracksPick, LibraryId, LibraryPick,
    LibrarySavePick,
};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::filters::blocked::{BlockKind, BlockedArtist};
use crate::keys::ListKey;
use crate::reactions::DislikeUndo;
use crate::reactions::order::{OrderList, OrderTarget};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryList {
    pub key: ListKey,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlay {
    pub key: ListKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shuffle: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub genres: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryUrn {
    pub urn: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryToggle {
    pub urn: String,
    pub on: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryMoveSuperlike {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryUndoDislike {
    pub undo: DislikeUndo,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryOrder {
    pub list: OrderList,
    pub urn: String,
    pub target: OrderTarget,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryOrderReset {
    pub list: OrderList,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryCommentLikes {
    pub track: String,
    pub comments: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryLikeComment {
    pub track: String,
    pub comment: String,
    pub on: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryMoments {
    pub track: String,
    pub duration_ms: u64,
    #[serde(default)]
    #[ts(optional)]
    pub at: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryReact {
    pub track: String,
    pub second: u32,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryBlock {
    pub entry: BlockedArtist,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryUnblock {
    pub kind: BlockKind,
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySyncRetry {
    #[serde(default)]
    #[ts(optional)]
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryActionHistoryPage {
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}
