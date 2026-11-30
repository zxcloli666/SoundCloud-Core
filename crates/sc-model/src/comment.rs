use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::User;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct Comment {
    #[ts(type = "number")]
    pub id: i64,
    pub urn: String,
    pub body: String,
    pub created_at: String,
    pub timestamp: Option<u32>,
    #[ts(type = "number")]
    pub track_id: i64,
    pub user: User,
}
