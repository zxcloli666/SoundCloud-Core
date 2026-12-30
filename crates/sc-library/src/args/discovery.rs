use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::discovery::play::RandomKind;
use crate::discovery::search::{SearchLayout, SearchView};
use crate::discovery::typing::SearchBox;
use crate::keys::ListKey;
use crate::kinds::SearchMode;
use crate::pages::ClusterId;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySearchQuery {
    pub q: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySearchPrefs {
    #[serde(default)]
    #[ts(optional)]
    pub mode: Option<SearchMode>,
    #[serde(default)]
    #[ts(optional)]
    pub view: Option<SearchView>,
    #[serde(default)]
    #[ts(optional)]
    pub layout: Option<SearchLayout>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySearchFrom {
    pub urn: String,
    #[serde(default)]
    #[ts(optional)]
    pub moments: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryResolve {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryFilter {
    pub key: ListKey,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    #[ts(optional)]
    pub genres: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlayCluster {
    pub key: ListKey,
    pub cluster: ClusterId,
    pub start: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryRandom {
    pub kind: RandomKind,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryGenreAura {
    pub urns: Vec<String>,
    pub count: u32,
    #[serde(default)]
    #[ts(optional)]
    pub fallback: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryType {
    #[serde(rename = "box")]
    #[ts(rename = "box")]
    pub field: SearchBox,
    pub text: String,
    #[serde(default)]
    #[ts(optional)]
    pub now: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryStation {
    pub station: ClusterId,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlayAlbum {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPlayGenreShelf {
    pub genre: String,
    #[serde(default)]
    #[ts(optional)]
    pub start: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryMomentLeave {
    pub urn: String,
    pub share: f64,
    pub finished: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryMomentListenFull {
    pub urn: String,
    #[serde(default)]
    #[ts(type = "number | undefined")]
    pub start_ms: u64,
}
