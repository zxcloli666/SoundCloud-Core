use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::matrix::QrMatrix;
use crate::fail::KeychainReason;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QrMode {
    Pull,
    Push,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QrStatus {
    #[default]
    Idle,
    Creating,
    Keychain,
    Pending,
    Claimed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QrErrorKind {
    Failed,
    SignInRequired,
    Unreachable,
    Limited,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct QrError {
    pub kind: QrErrorKind,
    pub message: Option<String>,
    pub retry_after_s: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct QrView {
    pub status: QrStatus,
    pub mode: Option<QrMode>,
    pub payload: Option<String>,
    pub matrix: Option<QrMatrix>,
    pub expires_at: Option<u64>,
    pub keychain: Option<KeychainReason>,
    pub error: Option<QrError>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApproveStatus {
    #[default]
    Idle,
    Ready,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApproveErrorKind {
    Invalid,
    Expired,
    Reauth,
    SignInRequired,
    Limited,
    Unreachable,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ApproveError {
    pub kind: ApproveErrorKind,
    pub retry_after_s: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ApproveView {
    pub status: ApproveStatus,
    pub mode: Option<QrMode>,
    pub account: Option<String>,
    pub replaces: bool,
    pub error: Option<ApproveError>,
}
