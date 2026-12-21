use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayOrderFailure {
    Declined,
    Relink,
    Aborted,
    Expired,
    ConfirmClosed,
    BindNeeded,
    ChargeInProgress,
    MethodUnavailable,
    MemberOfPlan,
    TooManyMembers,
    OfferNeedsBind,
    OfferUsed,
    OfferDeviceUsed,
    OfferCardUsed,
    AlreadyOwned,
    OutOfStock,
    ItemUnavailable,
    Shape,
    Network,
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCardFailure {
    Busy,
    Limit,
    Unavailable,
    Bundle,
    Declined,
    Rejected,
    Closed,
    Expired,
    InUse,
    Page,
    Timeout,
    Network,
}

impl PayCardFailure {
    pub const fn resendable(self) -> bool {
        matches!(
            self,
            Self::Timeout | Self::Network | Self::Expired | Self::Closed | Self::Page | Self::Busy
        )
    }

    pub const fn cancel_reason(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Limit => "limit",
            Self::Unavailable => "unavailable",
            Self::Bundle => "bundle",
            Self::Declined => "declined",
            Self::Rejected => "rejected",
            Self::Closed => "closed",
            Self::Expired => "expired",
            Self::InUse => "card_in_use",
            Self::Page => "page",
            Self::Timeout => "timeout",
            Self::Network => "network",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PaySbpFailure {
    Exists,
    Qr,
    Ambiguous,
    Other,
    Limit,
    Unavailable,
    Network,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayTrialRefusal {
    Used,
    HasStar,
    DeviceUsed,
    CardUsed,
    NoMethods,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayRedeemFailure {
    Used,
    Unknown,
    Revoked,
    Expired,
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PaySharedFailure {
    InviteInvalid,
    PlanFull,
    PlanExpired,
    OwnPlan,
    OwnerOfPlan,
    AlreadyMember,
    InOtherPlan,
    MemberOfPlan,
    TooManyMembers,
    RemovalLimit,
    NotAMember,
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayRefFailure {
    Unknown,
    Own,
    NotFirst,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "error", rename_all = "snake_case")]
#[ts(tag = "kind", content = "error", rename_all = "snake_case")]
pub enum PayCodeError {
    Redeem(PayRedeemFailure),
    Shared(PaySharedFailure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    Status { status: u16, code: Option<String> },
    Shape,
    Network(String),
    Decode,
}

impl ClientError {
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Status { code, .. } => code.as_deref(),
            _ => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Status { status, .. } => Some(*status),
            _ => None,
        }
    }
}

pub use crate::failure_map::*;
