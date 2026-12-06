use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::code::PayCodeKind;
use crate::error::{
    PayCardFailure, PayCodeError, PayOrderFailure, PayRefFailure, PaySbpFailure, PaySharedFailure,
    PayTrialRefusal,
};
use crate::shared_types::{
    PayBindView, PayGift, PayQrMatrix, PayReferral, PaySharedMember, PaySharedMembership,
    PaySharedOwner, PaySharedRole,
};
use crate::status::PayTrialOutcome;
use crate::types::PayMethodId;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayBindsView {
    pub loading: bool,
    pub loaded: bool,
    pub methods: Vec<PayBindView>,
    pub removing: Option<PayMethodId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCardLinkPhase {
    #[default]
    Idle,
    Starting,
    Form,
    Working,
    Linked,
    Refused,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCardWorkerPhase {
    Sending,
    Confirm,
    Checking,
    Linking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCardField {
    Number,
    Expiry,
    Cvv,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayCardLinkView {
    pub phase: PayCardLinkPhase,
    pub method: Option<PayMethodId>,
    pub trial: bool,
    pub for_checkout: bool,
    pub worker_phase: Option<PayCardWorkerPhase>,
    pub via_3ds: bool,
    pub invalid_fields: Vec<PayCardField>,
    pub held_last4: Option<String>,
    pub failure: Option<PayCardFailure>,
    pub resendable: bool,
    pub trial_outcome: Option<PayTrialOutcome>,
    pub trial_refusal: Option<PayTrialRefusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PaySbpLinkPhase {
    #[default]
    Idle,
    Starting,
    Waiting,
    Linked,
    Refused,
    Expired,
    Failed,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySbpLinkView {
    pub phase: PaySbpLinkPhase,
    pub method: Option<PayMethodId>,
    pub trial: bool,
    pub for_checkout: bool,
    pub qr_uri: Option<String>,
    pub qr_png: Option<String>,
    pub qr_matrix: Option<PayQrMatrix>,
    #[ts(type = "number | null")]
    pub expires_at: Option<i64>,
    pub failure: Option<PaySbpFailure>,
    pub relinked: bool,
    pub trial_outcome: Option<PayTrialOutcome>,
    pub trial_refusal: Option<PayTrialRefusal>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedView {
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<PaySharedFailure>,
    pub role: PaySharedRole,
    pub owner: Option<PaySharedOwner>,
    pub member_of: Option<PaySharedMembership>,
    pub member_days_left: u32,
    pub busy: bool,
    pub members: Vec<PaySharedMember>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayRedeemResult {
    pub plan_id: String,
    pub period_days: i32,
    #[ts(type = "number")]
    pub premium_until: i64,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayRedeemView {
    pub raw: String,
    pub kind: PayCodeKind,
    pub body: String,
    pub formatted: String,
    pub valid: bool,
    pub submitting: bool,
    pub error: Option<PayCodeError>,
    pub last_redeemed: Option<PayRedeemResult>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayGrowthView {
    pub gifts_loading: bool,
    pub gifts: Vec<PayGift>,
    pub referral_loading: bool,
    pub referral: Option<PayReferral>,
    pub ref_checking: bool,
    pub ref_error: Option<PayRefFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
pub enum PayNotice {
    BindRemovedCard,
    BindRemovedSbp,
    BindRemoveFailed,
    SubscriptionCanceled,
    SubscriptionCancelFailed,
    TrialCanceled,
    TrialCancelFailed,
    SeatRemoved,
    InviteRegenerated,
    LeftShared,
    SharedFailed { error: PaySharedFailure },
    CheckoutFailed { error: PayOrderFailure },
}
