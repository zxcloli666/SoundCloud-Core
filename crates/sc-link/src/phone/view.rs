use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PhonePhase {
    #[default]
    Starting,
    Waiting,
    Received,
    Completed,
    Mismatch,
    Failed,
    Expired,
}

impl PhonePhase {
    pub(crate) fn is_final(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Mismatch | Self::Failed | Self::Expired
        )
    }

    pub(crate) fn step(self) -> u8 {
        match self {
            Self::Received => 1,
            Self::Completed => 2,
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PhoneAccount {
    pub username: String,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PhoneView {
    pub active: bool,
    pub dialog_open: bool,
    pub phase: PhonePhase,
    pub account: Option<PhoneAccount>,
    pub step: u8,
    pub minutes: u32,
    pub can_reopen: bool,
    pub browser_failed: bool,
    pub paste_invalid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PhoneDone {
    pub phase: PhonePhase,
    pub dialog_open: bool,
}
