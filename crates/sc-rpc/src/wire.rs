use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Slice(SliceMsg),
    Snapshot(SnapshotMsg),
    Event(EventMsg),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Subscribe { keys: Vec<String> },
    Unsubscribe { keys: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SliceMsg {
    pub key: Arc<str>,
    pub version: u64,
    pub value: Arc<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct SnapshotMsg {
    pub keys: Vec<String>,
    pub slices: Vec<SliceMsg>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct EventMsg {
    pub name: Arc<str>,
    pub payload: Arc<Value>,
}
