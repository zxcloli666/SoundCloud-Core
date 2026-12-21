use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::{LocalFilter, LocalSort};

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalIdArg {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalIdsArg {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalPlaylistCreateArg {
    pub title: String,
    #[serde(default)]
    #[serde(alias = "trackIds")]
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalPlaylistRenameArg {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalPlaylistTracksArg {
    pub id: String,
    #[serde(alias = "trackIds")]
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalQueryArg {
    pub query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalSortArg {
    pub sort: LocalSort,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalFilterArg {
    pub filter: LocalFilter,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalOpenPlaylistArg {
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LocalPlayScope {
    #[default]
    View,
    Library,
    Playlist,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LocalPlayArg {
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<LocalPlayScope>,
    #[serde(default)]
    #[ts(optional)]
    #[serde(alias = "playlistId")]
    pub playlist_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub urns: Option<Vec<String>>,
    #[serde(default)]
    pub shuffle: bool,
}
