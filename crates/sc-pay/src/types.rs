use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::promo::PayPlanBonusTag;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayMethodId {
    Sbp,
    CardRu,
    CardIntl,
    Crypto,
    CryptoTg,
    Stars,
}

impl PayMethodId {
    pub const ORDER: [Self; 6] = [
        Self::Sbp,
        Self::CardRu,
        Self::CardIntl,
        Self::Crypto,
        Self::CryptoTg,
        Self::Stars,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sbp => "sbp",
            Self::CardRu => "card_ru",
            Self::CardIntl => "card_intl",
            Self::Crypto => "crypto",
            Self::CryptoTg => "crypto_tg",
            Self::Stars => "stars",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
pub enum PayCurrency {
    #[default]
    RUB,
    USD,
    XTR,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayTierId {
    #[default]
    Solo,
    Duo,
    Family,
}

impl PayTierId {
    pub const fn is_shared(self) -> bool {
        !matches!(self, Self::Solo)
    }

    pub const fn as_shared_str(self) -> Option<&'static str> {
        match self {
            Self::Solo => None,
            Self::Duo => Some("duo"),
            Self::Family => Some("family"),
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "duo" => Self::Duo,
            "family" => Self::Family,
            _ => Self::Solo,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayRecipient {
    #[default]
    SelfPass,
    Gift,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayStep {
    #[default]
    Overview,
    Method,
    Card,
    Sbp,
    Pay,
    Success,
    Redeem,
    Manage,
    Invite,
    Gifts,
    Plan,
    Trial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayIntent {
    Buy,
    Extend,
    Trial,
    Gift,
    Invite,
    Confirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayRegionTag {
    Ru,
    World,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayOnceFlow {
    Open,
    Qr,
    Charge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayBindFlow {
    Qr,
    CardForm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPrice {
    #[serde(rename = "RUB")]
    #[ts(rename = "RUB", type = "number")]
    pub rub: i64,
    #[serde(rename = "USD")]
    #[ts(rename = "USD", type = "number")]
    pub usd: i64,
    #[serde(rename = "XTR", default)]
    #[ts(rename = "XTR", type = "number | null")]
    pub xtr: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPlan {
    pub id: String,
    pub months: u32,
    #[ts(type = "number")]
    pub period_days: i64,
    pub savings_pct: u32,
    pub price: PayPrice,
    #[serde(default)]
    pub list_price: Option<PayPrice>,
    #[serde(default)]
    pub promo_discount_pct: u32,
    #[serde(default)]
    pub bonus_tag: Option<PayPlanBonusTag>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySharedTier {
    pub tier: PayTierId,
    pub seats: u32,
    pub plans: Vec<PayPlan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayMethodBind {
    pub flow: PayBindFlow,
    pub currency: PayCurrency,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayMethod {
    pub id: PayMethodId,
    pub tag: PayRegionTag,
    pub currency: PayCurrency,
    pub flow: PayOnceFlow,
    pub bind: Option<PayMethodBind>,
    pub renew_plans: Vec<String>,
    #[serde(default)]
    pub renew_offers: bool,
    #[ts(type = "number | null")]
    pub period_days: Option<i64>,
    pub gift: bool,
    pub shared: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayAltKind {
    App,
    Web,
    Mini,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayAltLink {
    pub kind: PayAltKind,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayOrderStatus {
    Pending,
    Granted,
    Failed,
    Expired,
    Refunded,
    #[serde(other)]
    Unknown,
}

impl PayOrderStatus {
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Self::Pending | Self::Unknown)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PaySourceCategory {
    Paid,
    Code,
    Supporter,
    Admin,
    Community,
    Trial,
    Referral,
    Shared,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PaySource {
    pub category: PaySourceCategory,
    #[ts(type = "number")]
    pub ends_at: i64,
    pub renews: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayContinueMode {
    Rebind,
    BindZero,
    PrepayExtend,
    ChooseMethod,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayContinuePlan {
    pub mode: PayContinueMode,
    #[serde(default)]
    pub method: Option<PayMethodId>,
    #[ts(type = "number")]
    pub preserve_until: i64,
    #[ts(type = "number")]
    pub amount_minor: i64,
    pub currency: PayCurrency,
    #[serde(default)]
    pub tier: PayTierId,
    #[serde(default)]
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayRenewal {
    #[ts(type = "number")]
    pub at: i64,
    #[ts(type = "number")]
    pub amount_minor: i64,
    pub currency: PayCurrency,
    #[ts(type = "number")]
    pub period_days: i64,
    pub method: PayMethodId,
    pub trial: bool,
    pub relink: bool,
    pub needs_confirm: bool,
    #[serde(default)]
    pub tier: PayTierId,
    #[serde(default)]
    pub plan_id: Option<String>,
    #[serde(default, rename = "continue")]
    pub continue_plan: Option<PayContinuePlan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayPausedRenewal {
    #[serde(default)]
    pub tier: PayTierId,
    #[serde(default)]
    pub plan_id: Option<String>,
    pub method: String,
    pub period_days: u32,
    pub remaining_days: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayDiscordLink {
    pub discord_id: String,
    pub username: Option<String>,
    pub global_name: Option<String>,
    pub avatar_url: Option<String>,
    pub is_booster: bool,
    pub has_star_role: bool,
    #[ts(type = "number")]
    pub linked_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
}
