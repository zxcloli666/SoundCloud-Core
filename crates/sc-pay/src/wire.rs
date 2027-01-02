use sc_pay_card::Bundle;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lossy;
use crate::promo::{PayOrderPromoBonus, PayPromo};
use crate::shared_types::{
    PayBindView, PayGift, PaySharedMembership, PaySharedOwner, PaySharedRole, PayTrialActive,
    PayTrialGrant, PayTrialMethodTerms,
};
use crate::shop::{ShopOrderResult, ShopProductKind};
use crate::types::{
    PayAltLink, PayBindFlow, PayCurrency, PayDiscordLink, PayMethod, PayMethodId, PayOrderStatus,
    PayPausedRenewal, PayPlan, PayRenewal, PaySharedTier, PaySource, PayTierId,
};

#[derive(Clone, Debug, Deserialize)]
pub struct PlansPayload {
    pub plans: Vec<PayPlan>,
    #[serde(deserialize_with = "lossy::list")]
    pub shared: Vec<PaySharedTier>,
    #[serde(deserialize_with = "lossy::list")]
    pub methods: Vec<PayMethod>,
    #[serde(default)]
    pub promo: Option<PayPromo>,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OrderActionPayload {
    Qr {
        qr: String,
        url: Option<String>,
    },
    Open {
        url: String,
        #[serde(default, deserialize_with = "lossy::list")]
        alt: Vec<PayAltLink>,
    },
    Wait,
    Confirm {
        url: String,
        bundle: Bundle,
    },
    Run {
        bundle: Bundle,
        params: Value,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Deserialize)]
pub struct OrderPayload {
    pub order_id: String,
    pub status: PayOrderStatus,
    pub reason: Option<String>,
    pub method: PayMethodId,
    pub plan_id: String,
    pub tier: String,
    pub amount_minor: i64,
    pub currency: PayCurrency,
    pub recurring: bool,
    pub gift: bool,
    pub gift_code: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    pub paid_at: Option<i64>,
    pub granted_at: Option<i64>,
    pub premium_until: i64,
    pub action: Option<OrderActionPayload>,
    #[serde(default)]
    pub product_kind: Option<ShopProductKind>,
    #[serde(default)]
    pub product_ref: Option<String>,
    #[serde(default)]
    pub shop_result: Option<ShopOrderResult>,
    #[serde(default)]
    pub promo_discount_pct: Option<u32>,
    #[serde(default)]
    pub promo_bonus: Option<PayOrderPromoBonus>,
    #[serde(default)]
    pub fallback_available: bool,
    #[serde(default)]
    pub step: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TrialPayload {
    pub available: bool,
    pub days: i64,
    #[serde(deserialize_with = "lossy::list")]
    pub methods: Vec<PayMethodId>,
    #[serde(default, deserialize_with = "lossy::list")]
    pub method_terms: Vec<PayTrialMethodTerms>,
    pub reason: Option<String>,
    #[serde(default, deserialize_with = "lossy::single")]
    pub active: Option<PayTrialActive>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SubscriptionPayload {
    pub premium: bool,
    pub premium_until: i64,
    pub star_since: Option<i64>,
    pub last_ended_at: Option<i64>,
    #[serde(deserialize_with = "lossy::list")]
    pub sources: Vec<PaySource>,
    #[serde(default, deserialize_with = "lossy::single")]
    pub renewal: Option<PayRenewal>,
    #[serde(default, deserialize_with = "lossy::single")]
    pub paused_renewal: Option<PayPausedRenewal>,
    pub trial: TrialPayload,
    pub discord: Option<PayDiscordLink>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BindsPayload {
    #[serde(deserialize_with = "lossy::list")]
    pub methods: Vec<PayBindView>,
    pub trial: Option<TrialPayload>,
}

#[derive(Clone, Deserialize)]
pub struct PayQrPayload {
    pub uri: String,
    pub png: String,
}

#[derive(Clone, Deserialize)]
pub struct RunnerPayload {
    pub bundle: Bundle,
    pub params: Value,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BindStartPayload {
    Open {
        session_id: i64,
        method: PayMethodId,
        flow: PayBindFlow,
        expires_at: i64,
        qr: Option<PayQrPayload>,
        runner: Option<Box<RunnerPayload>>,
    },
    Granted {
        trial: PayTrialGrant,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindStepState {
    Linked,
    Failed,
    Expired,
    #[serde(other)]
    Pending,
}

#[derive(Clone, Deserialize)]
pub struct BindStepPayload {
    pub state: BindStepState,
    pub reason: Option<String>,
    pub qr: Option<PayQrPayload>,
    pub page_url: Option<String>,
    pub trial: Option<PayTrialGrant>,
    pub trial_refused: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CancelPayload {
    pub ok: bool,
    pub premium_until: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RedeemPayload {
    pub ok: bool,
    pub plan_id: String,
    pub period_days: i32,
    pub premium_until: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SharedOverviewPayload {
    pub role: PaySharedRole,
    #[serde(default, deserialize_with = "lossy::single")]
    pub owner: Option<PaySharedOwner>,
    #[serde(default, deserialize_with = "lossy::single")]
    pub member_of: Option<PaySharedMembership>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GiftsPayload {
    pub gifts: Vec<PayGift>,
}

#[derive(Clone, Deserialize)]
pub struct InvitePayload {
    pub invite_code: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RefCheckPayload {
    pub bonus_days: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckoutBody {
    pub plan_id: String,
    pub method: PayMethodId,
    pub recurring: bool,
    pub idempotency_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gift: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<PayTierId>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub ref_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_pay: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContinueRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<PayMethodId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_pay: Option<String>,
}
