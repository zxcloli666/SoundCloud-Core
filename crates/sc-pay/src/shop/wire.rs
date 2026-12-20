use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::types::{
    CustomTagStatus, ShopMethodOption, ShopProductKind, TagCaseKind, TagCaseOddsMode,
    TagCaseOverflowPolicy, TagCaseRewardKind, TagRarity, TagSaleMode, TierOdds,
};
use crate::lossy;
use crate::types::{PayCurrency, PayMethodId, PayOrderStatus};
use crate::wire::OrderActionPayload;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopTagSku {
    pub id: String,
    pub slug: String,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    pub rarity: TagRarity,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    pub sale_mode: TagSaleMode,
    #[ts(type = "number")]
    pub price_rub: i64,
    #[ts(type = "number")]
    pub price_usd_cents: i64,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub price_xtr: Option<i64>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub starts_at: Option<i64>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub ends_at: Option<i64>,
    #[serde(default)]
    pub stock_limit: Option<i32>,
    #[serde(default)]
    pub stock_sold: i32,
    #[serde(default)]
    pub remaining_stock: Option<i32>,
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopTagCaseItem {
    pub id: String,
    pub reward_kind: TagCaseRewardKind,
    #[serde(default)]
    pub sku_id: Option<String>,
    #[serde(default)]
    pub rarity: Option<TagRarity>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub weight: u32,
    #[serde(default)]
    pub effective_chance_bps: u32,
    #[serde(default)]
    pub owned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopTagCase {
    pub id: String,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub kind: TagCaseKind,
    #[serde(default)]
    pub theme: Option<String>,
    #[ts(type = "number")]
    pub price_rub: i64,
    #[ts(type = "number")]
    pub price_usd_cents: i64,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub price_xtr: Option<i64>,
    pub odds_mode: TagCaseOddsMode,
    #[serde(default)]
    pub tier_odds: Option<TierOdds>,
    #[serde(default)]
    pub overflow_policy: Option<TagCaseOverflowPolicy>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub starts_at: Option<i64>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub ends_at: Option<i64>,
    #[serde(default)]
    pub stock_limit: Option<i32>,
    #[serde(default)]
    pub stock_sold: i32,
    #[serde(default)]
    pub remaining_stock: Option<i32>,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub unowned_count: u32,
    #[serde(default)]
    pub items: Vec<ShopTagCaseItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopCustomTagSubmission {
    pub id: String,
    #[serde(default)]
    pub order_id: Option<String>,
    pub status: CustomTagStatus,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub attempts_used: u32,
    #[serde(default)]
    pub max_attempts: u32,
    #[serde(default)]
    pub reject_reason: Option<String>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub reviewed_at: Option<i64>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopCustomTagConfig {
    pub enabled: bool,
    #[ts(type = "number")]
    pub price_rub: i64,
    #[ts(type = "number")]
    pub price_usd_cents: i64,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub price_xtr: Option<i64>,
    #[serde(default)]
    pub max_attempts: u32,
    #[serde(default)]
    pub submissions: Vec<ShopCustomTagSubmission>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TagShopPayload {
    #[serde(default)]
    pub skus: Vec<ShopTagSku>,
    #[serde(default)]
    pub cases: Vec<ShopTagCase>,
    #[serde(default)]
    pub owned_slugs: Vec<String>,
    pub custom_tag: ShopCustomTagConfig,
    #[serde(default, deserialize_with = "lossy::list")]
    pub methods: Vec<ShopMethodOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopCheckoutBody {
    pub product_kind: ShopProductKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_ref: Option<String>,
    pub method: PayMethodId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopTagGrant {
    pub id: String,
    pub slug: String,
    pub label: String,
    #[serde(default)]
    pub gradient: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    pub rarity: TagRarity,
    pub source: String,
    pub sync_state: String,
    #[ts(type = "number")]
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopCaseOpeningView {
    pub id: String,
    pub case_id: String,
    pub reward_kind: TagCaseRewardKind,
    #[serde(default)]
    pub sku_id: Option<String>,
    #[serde(default)]
    pub custom_submission_id: Option<String>,
    #[serde(default)]
    pub rolled_rarity: Option<TagRarity>,
    #[serde(default)]
    pub rolled_label: Option<String>,
    #[serde(default)]
    pub rolled_gradient: Option<String>,
    #[serde(default)]
    pub rolled_style: Option<String>,
    #[serde(default)]
    pub effective_chance_bps: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShopOrderResult {
    pub kind: ShopProductKind,
    #[serde(default)]
    pub grant: Option<ShopTagGrant>,
    #[serde(default)]
    pub opening: Option<ShopCaseOpeningView>,
    #[serde(default)]
    pub submission: Option<ShopCustomTagSubmission>,
}

#[derive(Clone, Deserialize)]
pub struct ShopOrderPayload {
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
    pub product_kind: ShopProductKind,
    #[serde(default)]
    pub product_ref: Option<String>,
    #[serde(default)]
    pub shop_result: Option<ShopOrderResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SubmitCustomTagBody {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}
