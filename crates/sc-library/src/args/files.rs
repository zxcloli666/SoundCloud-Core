use sc_app::PickText;
use sc_cache::ExportFormat;
use serde::Deserialize;
use ts_rs::TS;

use crate::keys::ListKey;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryExportPick {
    pub key: ListKey,
    pub title: String,
    pub format: ExportFormat,
    #[serde(default)]
    #[ts(optional)]
    pub dialog: Option<PickText>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibrarySavePick {
    pub urn: String,
    #[serde(default)]
    #[ts(optional)]
    pub dialog: Option<PickText>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryPick {
    #[serde(default)]
    #[ts(optional)]
    pub dialog: Option<PickText>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LibraryId {
    pub id: String,
}
