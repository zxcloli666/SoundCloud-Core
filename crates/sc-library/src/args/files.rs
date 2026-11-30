use sc_cache::ExportFormat;
use serde::Deserialize;
use ts_rs::TS;

use crate::keys::ListKey;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryExport {
    pub key: ListKey,
    pub title: String,
    pub format: ExportFormat,
    pub root: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibrarySave {
    pub urn: String,
    pub dest: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryId {
    pub id: String,
}
