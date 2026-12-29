use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::shared_types::PayQrMatrix;
use crate::shop::ShopMethodOption;
use crate::types::PayMethodId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum GiftBoxTheme {
    Newyear,
    PinkY2k,
    NoirGold,
    Cyber,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxPlanOption {
    pub id: String,
    pub months: i32,
    pub period_days: i32,
    #[serde(default)]
    pub savings_pct: i32,
    #[ts(type = "number")]
    pub price_rub: i64,
    #[ts(type = "number")]
    pub price_usd_cents: i64,
    #[ts(type = "number")]
    pub price_xtr: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxTagOption {
    pub id: String,
    pub slug: String,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    pub rarity: String,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub exclusive: bool,
    #[ts(type = "number")]
    pub price_rub: i64,
    #[ts(type = "number")]
    pub price_usd_cents: i64,
    #[ts(type = "number")]
    pub price_xtr: i64,
    #[serde(default)]
    pub star_bonus_days: u32,
    #[serde(default)]
    pub collections: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxCatalogPayload {
    pub combo_discount_pct: i32,
    pub themes: Vec<String>,
    pub plans: Vec<GiftBoxPlanOption>,
    pub tags: Vec<GiftBoxTagOption>,
    pub methods: Vec<ShopMethodOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxTagView {
    #[serde(default)]
    pub sku_id: Option<String>,
    pub slug: String,
    pub label: String,
    pub rarity: String,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxPublicView {
    pub token: String,
    pub code: String,
    pub share_url: String,
    pub status: String,
    pub theme: String,
    #[serde(default)]
    pub from_name: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub plan_id: Option<String>,
    #[serde(default)]
    pub period_days: i32,
    #[serde(default)]
    pub combo_discount_pct: i32,
    #[serde(default)]
    pub tag: Option<GiftBoxTagView>,
    #[serde(default)]
    pub granted_tag: Option<GiftBoxTagView>,
    #[serde(default)]
    pub compensation_days: i32,
    #[serde(default)]
    pub bonus_star_days: u32,
    #[serde(default)]
    #[ts(type = "number")]
    pub created_at: i64,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub claimed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxReplacementTag {
    pub id: String,
    pub slug: String,
    pub label: String,
    pub rarity: String,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxInspectPayload {
    pub gift_box: GiftBoxPublicView,
    #[serde(default)]
    pub already_owned_tag: bool,
    #[serde(default)]
    pub replacement_tags: Vec<GiftBoxReplacementTag>,
    #[serde(default)]
    pub fallback_compensation_days: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxCheckoutBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_sku_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub method: PayMethodId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_pay: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxClaimBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement_tag_sku_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxClaimResult {
    pub ok: bool,
    #[serde(default)]
    #[ts(type = "number")]
    pub premium_until: i64,
    #[serde(default)]
    pub granted_days: i32,
    #[serde(default)]
    pub compensation_days: i32,
    #[serde(default)]
    pub bonus_star_days: u32,
    #[serde(default)]
    pub granted_tag: Option<GiftBoxTagView>,
    #[serde(default)]
    pub gift_box: Option<GiftBoxPublicView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxMineResponse {
    #[serde(default)]
    pub gift_boxes: Vec<GiftBoxPublicView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GiftBoxOrderView {
    pub order_id: String,
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub action_type: Option<String>,
    #[serde(default)]
    pub pay_url: Option<String>,
    #[serde(default)]
    pub qr_matrix: Option<PayQrMatrix>,
    #[serde(default)]
    pub gift_box: Option<GiftBoxPublicView>,
}
