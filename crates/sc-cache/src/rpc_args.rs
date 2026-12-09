use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::offline::CollectionMeta;
use crate::request::Entry;

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct UrnArgs {
    pub urn: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct UrnsArgs {
    pub urns: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EnsureArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    #[serde(default)]
    pub background: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct SaveOfflineArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    #[serde(default)]
    pub refetch: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct PreloadArgs {
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub hover: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct LimitArgs {
    #[ts(type = "number")]
    pub limit_mb: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename_all = "camelCase")]
pub struct PurgeArgs {
    pub keep_urn: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct BulkStartArgs {
    pub scope: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct CollectionArgs {
    pub scope: String,
    pub meta: CollectionMeta,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ScopeArgs {
    pub scope: String,
}
