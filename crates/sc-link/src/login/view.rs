use sc_chat::LoginStep;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::fail::KeychainReason;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LoginPhase {
    #[default]
    Idle,
    Starting,
    Waiting,
    Stalled,
    Keychain,
    Failed,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LoginStage {
    Token,
    Extract,
    Finalizing,
}

impl From<LoginStep> for LoginStage {
    fn from(step: LoginStep) -> Self {
        match step {
            LoginStep::Token => Self::Token,
            LoginStep::Extract => Self::Extract,
            LoginStep::Finalizing => Self::Finalizing,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LoginErrorKind {
    Failed,
    Expired,
    Unreachable,
    Limited,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LoginError {
    pub kind: LoginErrorKind,
    pub message: Option<String>,
    pub retry_after_s: Option<u32>,
}

impl LoginError {
    pub(crate) fn of(kind: LoginErrorKind) -> Self {
        Self {
            kind,
            message: None,
            retry_after_s: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct LoginView {
    pub phase: LoginPhase,
    pub stage: Option<LoginStage>,
    pub url: Option<String>,
    pub error: Option<LoginError>,
    pub keychain: Option<KeychainReason>,
    pub browser_failed: bool,
    pub callback_slow: bool,
    pub sealed: bool,
}

impl LoginView {
    pub(crate) fn oauth_active(&self) -> bool {
        matches!(self.phase, LoginPhase::Starting | LoginPhase::Waiting)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
pub struct LoginStart {
    pub plain: bool,
    pub sealed_only: bool,
}
