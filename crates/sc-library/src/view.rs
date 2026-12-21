use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::ItemKind;
use crate::pages::PageData;

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct ListView {
    pub kind: ItemKind,
    pub items: Vec<String>,
    pub loading: bool,
    pub fetching: bool,
    pub loading_more: bool,
    pub more: bool,
    pub capped: bool,
    pub error: Option<ListError>,
    pub updated_at: u64,
    pub total: Option<u64>,
    pub sync: Option<CollectionInfo>,
    pub page: Option<PageData>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct ListError {
    pub status: Option<u16>,
    pub code: Option<String>,
    pub message: String,
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    Timeout,
    Busy,
    Soundcloud,
    ScBusy,
    Vibe,
    Offline,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CollectionState {
    Complete,
    Syncing,
    Stalled,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WaitKind {
    Syncing,
    Stalled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WaitLane {
    Read,
    Queue,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SyncWait {
    pub lane: WaitLane,
    #[serde(default)]
    pub ahead: u64,
    #[serde(default)]
    pub eta_seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct CollectionInfo {
    pub state: CollectionState,
    pub waiting: Option<WaitKind>,
    pub error_code: Option<String>,
    pub queued_since: Option<String>,
    pub waiting_since: Option<u64>,
    pub long_at: Option<u64>,
    pub retry_at: u64,
    pub wait: Option<SyncWait>,
    pub wait_at: u64,
    pub synced_items: Option<u64>,
    pub delivery: Option<Delivery>,
    pub unreadable: bool,
    pub track_count: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Sending,
    Blocked,
}
