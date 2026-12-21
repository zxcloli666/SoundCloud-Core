use sc_chat::{Millis, Seq, UserRef};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct PublicLogEntry {
    pub id: Uuid,
    pub by: UserRef,
    pub action: String,
    pub user: Option<UserRef>,
    pub seq: Option<Seq>,
    pub until: Option<Millis>,
    pub seconds: Option<u32>,
    pub reason: Option<String>,
    pub ts: Millis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct PublicLog {
    pub entries: Vec<PublicLogEntry>,
    pub next: Option<Uuid>,
}
