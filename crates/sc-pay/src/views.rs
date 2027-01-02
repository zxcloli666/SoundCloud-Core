use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{PayOrderFailure, PayTrialRefusal};
use crate::promo::{PayOrderPromoBonus, PayPlanBonusTag, PayPromo};
use crate::shared_types::{PayBindState, PayQrMatrix, PayRefBonus, PaySharedPreview, PayTrialMode};
use crate::shop::{ShopOrderResult, ShopProductKind};
use crate::status::{PayStarStatus, PayTrialOffer};
use crate::tenure::PayTenure;
use crate::text::PayText;
use crate::types::{
    PayAltLink, PayBindFlow, PayCurrency, PayDiscordLink, PayMethod, PayMethodId, PayOnceFlow,
    PayOrderStatus, PayPausedRenewal, PayPlan, PayRecipient, PayRegionTag, PayRenewal,
    PaySharedTier, PaySource, PayStep, PayTierId,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPlansView {
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<PayOrderFailure>,
    pub runner_supported: bool,
    pub plans: Vec<PayPlan>,
    pub shared: Vec<PaySharedTier>,
    pub methods: Vec<PayMethod>,
    pub promo: Option<PayPromo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPlanItem {
    pub id: String,
    pub months: u32,
    #[ts(type = "number")]
    pub period_days: i64,
    pub savings_pct: u32,
    pub price_text: String,
    pub list_price_text: Option<String>,
    pub per_month_text: Option<String>,
    pub selected: bool,
    pub promo_discount_pct: u32,
    pub bonus_tag: Option<PayPlanBonusTag>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayTierOption {
    pub id: PayTierId,
    pub people: u32,
    pub each_text: String,
    pub was_text: Option<String>,
    pub save_pct: u32,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayMethodOption {
    pub id: PayMethodId,
    pub tag: PayRegionTag,
    pub badge_tag: String,
    pub currency: PayCurrency,
    pub flow: PayOnceFlow,
    pub bind_flow: Option<PayBindFlow>,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayReceiptView {
    pub tier: PayTierId,
    pub is_gift: bool,
    pub months: u32,
    pub method: Option<PayMethodId>,
    pub recurring: bool,
    #[ts(type = "number | null")]
    pub next_renew_at: Option<i64>,
    #[ts(type = "number")]
    pub ref_days: i64,
    pub amount_text: String,
    pub list_amount_text: Option<String>,
    pub promo_discount_pct: u32,
    pub bonus_tag: Option<PayPlanBonusTag>,
    pub currency: PayCurrency,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayChooserView {
    pub step: PayStep,
    pub tier: PayTierId,
    pub recipient: PayRecipient,
    pub plan_id: Option<String>,
    pub method_id: Option<PayMethodId>,
    pub renew_pref: Option<bool>,
    pub ref_bonus: Option<PayRefBonus>,
    pub offer_id: Option<String>,
    pub plans: Vec<PayPlanItem>,
    pub tiers: Vec<PayTierOption>,
    pub methods: Vec<PayMethodOption>,
    pub currency: PayCurrency,
    pub amount_text: String,
    pub recurring: bool,
    pub via_bind: bool,
    pub bind_state: Option<PayBindState>,
    pub needs_link: bool,
    pub can_once: bool,
    pub renew_available: bool,
    #[ts(type = "number")]
    pub period_days: i64,
    pub shared_preview: Option<PaySharedPreview>,
    pub can_pay: bool,
    pub paying: bool,
    pub pay_error: Option<PayOrderFailure>,
    pub trial_method: Option<PayMethodId>,
    pub trial_mode: Option<PayTrialMode>,
    #[ts(type = "number")]
    pub trial_days: i64,
    #[ts(type = "number")]
    pub trial_initial_minor: i64,
    pub trial_amount_text: String,
    pub trial_zero_text: String,
    #[ts(type = "number | null")]
    pub trial_next_at: Option<i64>,
    pub trial_blocked: Option<PayTrialRefusal>,
    pub ask_trial: bool,
    pub buying: bool,
    pub back_step: Option<PayStep>,
    pub offer_second_text: Option<String>,
    pub offer_renews_text: Option<String>,
    #[ts(type = "number")]
    pub offer_grant_days: i64,
    #[ts(type = "number | null")]
    pub continue_until: Option<i64>,
    pub promo: Option<PayPromo>,
    pub receipt: PayReceiptView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayOrderPhase {
    #[default]
    Idle,
    Creating,
    Waiting,
    Refreshing,
    Confirming,
    Granted,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayConfirmState {
    Opening,
    Open,
    Closed,
    Failed,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind", rename_all = "snake_case")]
pub enum PayOrderActionView {
    Qr {
        payload: String,
        matrix: Option<PayQrMatrix>,
        url: Option<String>,
        #[serde(default)]
        can_refresh: bool,
        #[serde(default)]
        #[ts(type = "number | null")]
        expires_at: Option<i64>,
    },
    Open {
        url: String,
        alt: Vec<PayAltLink>,
    },
    Wait {
        charging: bool,
    },
    Confirm {
        state: PayConfirmState,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayOrderSummary {
    pub order_id: String,
    pub status: PayOrderStatus,
    pub reason: Option<String>,
    pub method: PayMethodId,
    pub plan_id: String,
    pub tier: PayTierId,
    #[ts(type = "number")]
    pub amount_minor: i64,
    pub currency: PayCurrency,
    pub formatted_amount: String,
    pub recurring: bool,
    pub gift: bool,
    pub gift_code: Option<String>,
    #[ts(type = "number | null")]
    pub expires_at: Option<i64>,
    #[ts(type = "number | null")]
    pub paid_at: Option<i64>,
    #[ts(type = "number | null")]
    pub granted_at: Option<i64>,
    #[ts(type = "number")]
    pub premium_until: i64,
    pub serial: String,
    pub product_kind: Option<ShopProductKind>,
    pub product_ref: Option<String>,
    pub shop_result: Option<ShopOrderResult>,
    pub promo_discount_pct: Option<u32>,
    pub promo_bonus: Option<PayOrderPromoBonus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayOrderView {
    pub phase: PayOrderPhase,
    pub order: Option<PayOrderSummary>,
    pub action: Option<PayOrderActionView>,
    pub failure: Option<PayOrderFailure>,
    pub relink: bool,
    pub qr_refreshes: u8,
    pub can_pay_once: bool,
    pub shop: bool,
    pub fallback_available: bool,
    pub fallback_loading: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySubscriptionView {
    pub loading: bool,
    pub loaded: bool,
    pub error: Option<PayOrderFailure>,
    pub premium: bool,
    #[ts(type = "number")]
    pub premium_until: i64,
    #[ts(type = "number | null")]
    pub star_since: Option<i64>,
    #[ts(type = "number | null")]
    pub last_ended_at: Option<i64>,
    pub sources: Vec<PaySource>,
    pub primary_source: Option<PaySource>,
    pub days_left: u32,
    pub renewal: Option<PayRenewal>,
    pub paused_renewal: Option<PayPausedRenewal>,
    pub trial: Option<PayTrialOffer>,
    pub discord: Option<PayDiscordLink>,
    pub status: Option<PayStarStatus>,
    pub line: Option<PayText>,
    pub tenure: Option<PayTenure>,
    pub canceling: bool,
}
