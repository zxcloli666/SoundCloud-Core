use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::conversation::UserRef;
use super::embed::Embed;
use super::ids::{ConvId, Millis, Seq};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ReportReason {
    Spam,
    Harassment,
    Doxxing,
    Illegal,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ReportInput {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    #[serde(alias = "seqFrom")]
    pub seq_from: Seq,
    #[serde(alias = "seqTo")]
    pub seq_to: Seq,
    pub reason: ReportReason,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct BackdropReport {
    #[serde(alias = "conversationId")]
    pub conversation_id: ConvId,
    #[serde(alias = "mediaId")]
    pub media_id: Uuid,
    pub reason: ReportReason,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DmPolicy {
    Everyone,
    Following,
    Nobody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ChatSettings {
    #[serde(alias = "dmPolicy")]
    pub dm_policy: DmPolicy,
    #[serde(alias = "readReceipts")]
    pub read_receipts: bool,
    pub typing: bool,
    #[serde(alias = "presenceShare")]
    pub presence_share: bool,
    pub blocked: Vec<UserRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ChatSettingsPatch"))]
#[serde(rename_all = "snake_case")]
pub struct SettingsPatch {
    #[serde(alias = "dmPolicy")]
    pub dm_policy: Option<DmPolicy>,
    #[serde(alias = "readReceipts")]
    pub read_receipts: Option<bool>,
    pub typing: Option<bool>,
    #[serde(alias = "presenceShare")]
    pub presence_share: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Presence {
    pub online: bool,
    #[serde(alias = "lastSeenAt")]
    pub last_seen_at: Option<Millis>,
    pub listening: Option<Embed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct UserCard {
    pub user: UserRef,
    pub contact: bool,
    pub blocked: bool,
    #[serde(alias = "canMessage")]
    pub can_message: bool,
    pub presence: Option<Presence>,
}
