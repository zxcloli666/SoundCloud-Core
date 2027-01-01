use serde_json::json;

use super::*;
use crate::types::{PayCurrency, PayMethodId, PayOrderStatus};

#[test]
fn tag_shop_payload_deserializes() {
    let raw = json!({
        "skus": [{
            "id": "sku-1",
            "slug": "neon-star",
            "label": "Neon Star",
            "description": "Bright tag",
            "rarity": "epic",
            "gradient": "linear-gradient(90deg,#f0f,#0ff)",
            "style": "glow",
            "sale_mode": "limited",
            "price_rub": 49900,
            "price_usd_cents": 599,
            "price_xtr": 250,
            "starts_at": 1700000000,
            "ends_at": 1700086400,
            "stock_limit": 100,
            "stock_sold": 25,
            "remaining_stock": 75,
            "owned": false,
            "available": true,
            "sort_order": 1
        }],
        "cases": [{
            "id": "case-1",
            "slug": "winter-case",
            "name": "Winter Case",
            "description": "Seasonal drops",
            "kind": "seasonal",
            "theme": "ice",
            "price_rub": 29900,
            "price_usd_cents": 399,
            "price_xtr": 150,
            "odds_mode": "rarity_tiers",
            "tier_odds": { "common": 60, "rare": 25, "epic": 12, "legendary": 3 },
            "overflow_policy": "proportional",
            "available": true,
            "unowned_count": 4,
            "items": [{
                "id": "item-1",
                "reward_kind": "tag_sku",
                "sku_id": "sku-1",
                "rarity": "epic",
                "label": "Neon Star",
                "weight": 100,
                "effective_chance_bps": 1200,
                "owned": false
            }]
        }],
        "owned_slugs": ["starter"],
        "custom_tag": {
            "enabled": true,
            "price_rub": 99900,
            "price_usd_cents": 1199,
            "price_xtr": 500,
            "max_attempts": 3,
            "submissions": [{
                "id": "sub-1",
                "order_id": "ord-1",
                "status": "pending_review",
                "label": "Custom",
                "attempts_used": 1,
                "max_attempts": 3,
                "created_at": 1700000000,
                "updated_at": 1700000100
            }]
        },
        "methods": []
    });
    let parsed: TagShopPayload = serde_json::from_value(raw).expect("tag shop payload parses");
    assert_eq!(parsed.skus.len(), 1);
    assert_eq!(parsed.skus[0].rarity, TagRarity::Epic);
    assert_eq!(parsed.skus[0].sale_mode, TagSaleMode::Limited);
    assert_eq!(parsed.cases.len(), 1);
    assert_eq!(parsed.cases[0].kind, TagCaseKind::Seasonal);
    assert_eq!(parsed.cases[0].odds_mode, TagCaseOddsMode::RarityTiers);
    assert_eq!(
        parsed.cases[0].overflow_policy,
        Some(TagCaseOverflowPolicy::Proportional)
    );
    assert_eq!(
        parsed.cases[0].items[0].reward_kind,
        TagCaseRewardKind::TagSku
    );
    assert_eq!(parsed.owned_slugs, vec!["starter"]);
    assert_eq!(
        parsed.custom_tag.submissions[0].status,
        CustomTagStatus::PendingReview
    );
}

#[test]
fn shop_order_and_bodies_round_trip() {
    let checkout = ShopCheckoutBody {
        product_kind: ShopProductKind::TagCase,
        product_ref: Some("winter-case".into()),
        method: PayMethodId::Sbp,
        idempotency_key: Some("idem-1".into()),
        source_pay: None,
    };
    let val = serde_json::to_value(&checkout).unwrap();
    assert_eq!(val["product_kind"], "tag_case");
    assert_eq!(val["method"], "sbp");

    let submit = SubmitCustomTagBody {
        label: "MyTag".into(),
        gradient: None,
        style: Some("outline".into()),
    };
    let submit_val = serde_json::to_value(&submit).unwrap();
    assert!(submit_val.get("gradient").is_none());
    assert_eq!(submit_val["style"], "outline");

    let order_raw = json!({
        "order_id": "ord-99",
        "status": "granted",
        "reason": null,
        "method": "card_ru",
        "plan_id": "",
        "tier": "solo",
        "amount_minor": 29900,
        "currency": "RUB",
        "recurring": false,
        "gift": false,
        "gift_code": null,
        "expires_at": null,
        "paid_at": 1700000001,
        "granted_at": 1700000002,
        "premium_until": 0,
        "action": null,
        "product_kind": "tag_case",
        "product_ref": "winter-case",
        "shop_result": {
            "kind": "tag_case",
            "opening": {
                "id": "open-1",
                "case_id": "case-1",
                "reward_kind": "custom_tag_slot",
                "custom_submission_id": "sub-2",
                "rolled_rarity": "legendary",
                "effective_chance_bps": 300
            }
        }
    });
    let order: ShopOrderPayload = serde_json::from_value(order_raw).expect("shop order parses");
    assert_eq!(order.status, PayOrderStatus::Granted);
    assert_eq!(order.currency, PayCurrency::RUB);
    assert_eq!(order.product_kind, Some(ShopProductKind::TagCase));
    let opening = order.shop_result.unwrap().opening.unwrap();
    assert_eq!(opening.reward_kind, TagCaseRewardKind::CustomTagSlot);
    assert_eq!(opening.rolled_rarity, Some(TagRarity::Legendary));
}

#[test]
fn product_kind_parses_ad_topup_and_unknown_variants() {
    let ad: ShopProductKind = serde_json::from_value(json!("ad_topup")).unwrap();
    assert_eq!(ad, ShopProductKind::AdTopup);
    assert_eq!(serde_json::to_value(ad).unwrap(), json!("ad_topup"));

    let unknown: ShopProductKind = serde_json::from_value(json!("future_kind")).unwrap();
    assert_eq!(unknown, ShopProductKind::Unknown);
}
