use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::{PayBindFlow, PayCurrency, PayMethodId, PayPrice, PayTierId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayTrialMode {
    Bind,
    Checkout,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTrialMethodTerms {
    pub method: PayMethodId,
    pub mode: PayTrialMode,
    #[ts(type = "number")]
    pub days: i64,
    #[ts(type = "number")]
    pub initial_amount_minor: i64,
    pub currency: PayCurrency,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTrialGrant {
    #[ts(type = "number")]
    pub ends_at: i64,
    #[ts(type = "number")]
    pub charge_at: i64,
    #[ts(type = "number")]
    pub amount_minor: i64,
    pub currency: PayCurrency,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTrialActive {
    pub method: PayMethodId,
    #[ts(type = "number")]
    pub ends_at: i64,
    #[ts(type = "number")]
    pub charge_at: i64,
    #[ts(type = "number")]
    pub amount_minor: i64,
    pub currency: PayCurrency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayBindState {
    Linked,
    Rebind,
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayBindView {
    pub method: PayMethodId,
    pub state: PayBindState,
    pub can_link: bool,
    pub flow: PayBindFlow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayQrMatrix {
    pub size: u32,
    pub dark: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedMember {
    pub sc_user_id: String,
    pub seat: i32,
    #[ts(type = "number")]
    pub joined_at: i64,
    #[ts(type = "number")]
    pub removable_at: i64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedOwner {
    pub tier: PayTierId,
    pub seats: u32,
    #[ts(type = "number")]
    pub ends_at: i64,
    pub invite_code: String,
    pub members: Vec<PaySharedMember>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedMembership {
    pub owner_sc_user_id: String,
    pub tier: PayTierId,
    #[ts(type = "number")]
    pub ends_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PaySharedRole {
    Owner,
    Member,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedPreview {
    pub tier: PayTierId,
    #[ts(type = "number")]
    pub from_personal_days: i64,
    #[ts(type = "number")]
    pub from_plan_days: i64,
    #[ts(type = "number")]
    pub carry_days: i64,
    #[ts(type = "number")]
    pub ends_at: i64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayGift {
    pub order_id: String,
    pub plan_id: String,
    pub period_days: i32,
    pub code: String,
    #[ts(type = "number")]
    pub created_at: i64,
    pub redeemed: bool,
    #[ts(type = "number | null")]
    pub redeemed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayReferral {
    pub code: String,
    #[ts(type = "number")]
    pub invited: i64,
    #[ts(type = "number")]
    pub days_earned: i64,
    #[ts(type = "number")]
    pub bonus_days: i64,
    #[ts(type = "number")]
    pub cap: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayRefBonus {
    pub code: String,
    #[ts(type = "number")]
    pub days: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayOfferTerms {
    pub id: String,
    pub plan_id: String,
    pub price: PayPrice,
    #[serde(default)]
    pub second_price: Option<PayPrice>,
    pub list_price: Option<PayPrice>,
    pub currency: PayCurrency,
    pub requires_bind: bool,
    #[ts(type = "number")]
    pub grant_days: i64,
    pub renews_at_price: Option<PayPrice>,
}
