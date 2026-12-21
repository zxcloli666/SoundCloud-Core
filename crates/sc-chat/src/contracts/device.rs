use serde::{Deserialize, Serialize};

use super::ids::{DeviceId, Millis};
use super::status::Tier;

pub const DEVICE_AGE_RULE_MS: Millis = 72 * 3_600_000;
pub const DEVICES_MAX: usize = 10;
pub const CAP_PUBLIC_CHAT: &str = "public_chat";

pub fn caps_with_public_chat(mut caps: Vec<String>) -> Vec<String> {
    if !caps.iter().any(|cap| cap == CAP_PUBLIC_CHAT) {
        caps.push(CAP_PUBLIC_CHAT.to_owned());
    }
    caps
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Active,
    Revoked,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct DeviceActions {
    pub confirm: bool,
    #[serde(alias = "notMe")]
    pub not_me: bool,
    pub remove: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct Device {
    pub id: DeviceId,
    pub platform: String,
    pub name: String,
    #[serde(alias = "appVersion")]
    pub app_version: String,
    pub tier: Tier,
    pub status: DeviceStatus,
    #[serde(alias = "createdAt")]
    pub created_at: Millis,
    #[serde(alias = "lastSeenAt")]
    pub last_seen_at: Millis,
    #[serde(alias = "historyUnlocked")]
    pub history_unlocked: bool,
    pub current: bool,
    pub actions: DeviceActions,
}
