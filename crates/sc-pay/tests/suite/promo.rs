use crate::common;

use common::fixtures::{not_found, order_payload, plans_payload, standard};
use common::{Rig, START_SECS, route};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, OFFER_KEY, ORDER_KEY, ORDER_POLL_MS, PLANS_KEY, PayChooserView, PayCurrency,
    PayLocalizedText, PayOfferSlice, PayOrderPhase, PayOrderPromoBonus, PayOrderView,
    PayPlanBonusTag, PayPlansView, PayPromo,
};
use serde_json::{Value, json};

fn promo_plans_payload() -> Value {
    let mut payload = plans_payload();
    payload["promo"] = json!({
        "id": "promo-ny-2027",
        "slug": "ny-2027",
        "theme": "winter",
        "badge": { "ru": "-25% + тег", "en": "-25% + tag" },
        "title": { "ru": "Зимняя акция", "en": "Winter Sale" },
        "subtitle": { "ru": "Скидка и редкий тег", "en": "Discount plus rare tag" },
        "starts_at": START_SECS - 3600,
        "ends_at": START_SECS + 86_400
    });
    let plans = payload["plans"].as_array_mut().unwrap();
    plans[1]["list_price"] = json!({ "RUB": 899, "USD": 1199, "XTR": 599 });
    plans[1]["promo_discount_pct"] = json!(17);
    plans[2]["list_price"] = json!({ "RUB": 2990, "USD": 3990, "XTR": 1990 });
    plans[2]["promo_discount_pct"] = json!(20);
    plans[2]["bonus_tag"] = json!({
        "case_id": "winter-case",
        "case_name": "Winter Case",
        "min_rarity": "rare",
        "max_rarity": "legendary",
        "fallback_days": 14
    });
    payload
}

#[tokio::test]
async fn plans_without_promo_deserialize_with_empty_promo_fields() {
    let rig = Rig::start(
        |hit| standard(route(hit)).unwrap_or_else(not_found),
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let plans: PayPlansView = rig.slice(PLANS_KEY);
    assert!(plans.loaded);
    assert_eq!(plans.promo, None);
    assert!(plans.plans.iter().all(|p| {
        p.list_price.is_none() && p.promo_discount_pct == 0 && p.bonus_tag.is_none()
    }));

    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.promo, None);
    assert!(chooser.plans.iter().all(|p| {
        p.list_price_text.is_none() && p.promo_discount_pct == 0 && p.bonus_tag.is_none()
    }));
    assert_eq!(chooser.receipt.list_amount_text, None);
    assert_eq!(chooser.receipt.promo_discount_pct, 0);
    assert_eq!(chooser.receipt.bonus_tag, None);
}

#[tokio::test]
async fn promo_populates_chooser_items_receipt_and_hides_bonus_on_gift_or_offer() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/plans" => Reply::json(200, &promo_plans_payload().to_string()),
            "/api/me/offer" => Reply::json(
                200,
                &json!({
                    "api": 2,
                    "offer": {
                        "id": "off-personal",
                        "plan_id": "m12",
                        "price": { "RUB": 1990, "USD": 2590 },
                        "list_price": { "RUB": 3588, "USD": 4788 },
                        "currency": "RUB",
                        "requires_bind": false,
                        "grant_days": 365,
                        "renews_at_price": null,
                        "ends_at": START_SECS + 3600,
                        "proof": { "plays": 0, "days": 0 }
                    }
                })
                .to_string(),
            ),
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.call("pay.open", json!({})).await;

    let expected_promo = PayPromo {
        id: "promo-ny-2027".into(),
        slug: "ny-2027".into(),
        theme: "winter".into(),
        badge: PayLocalizedText {
            ru: "-25% + тег".into(),
            en: "-25% + tag".into(),
        },
        title: PayLocalizedText {
            ru: "Зимняя акция".into(),
            en: "Winter Sale".into(),
        },
        subtitle: PayLocalizedText {
            ru: "Скидка и редкий тег".into(),
            en: "Discount plus rare tag".into(),
        },
        starts_at: Some(START_SECS - 3600),
        ends_at: Some(START_SECS + 86_400),
        applies_to_gifts: false,
        applies_to_recurring: false,
    };
    let expected_tag = PayPlanBonusTag {
        case_id: "winter-case".into(),
        case_name: "Winter Case".into(),
        min_rarity: "rare".into(),
        max_rarity: "legendary".into(),
        fallback_days: 14,
    };

    let plans: PayPlansView = rig.slice(PLANS_KEY);
    assert_eq!(plans.promo, Some(expected_promo.clone()));

    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.promo, Some(expected_promo.clone()));
    assert_eq!(chooser.plan_id.as_deref(), Some("m12"));
    assert_eq!(chooser.currency, PayCurrency::RUB);

    let m1 = chooser.plans.iter().find(|p| p.id == "m1").unwrap();
    assert_eq!(m1.list_price_text, None);
    assert_eq!(m1.promo_discount_pct, 0);
    assert_eq!(m1.bonus_tag, None);

    let m12 = chooser.plans.iter().find(|p| p.id == "m12").unwrap();
    assert_eq!(m12.list_price_text.as_deref(), Some("2990 ₽"));
    assert_eq!(m12.promo_discount_pct, 20);
    assert_eq!(m12.bonus_tag, Some(expected_tag.clone()));
    assert_eq!(chooser.receipt.list_amount_text.as_deref(), Some("2990 ₽"));
    assert_eq!(chooser.receipt.promo_discount_pct, 20);
    assert_eq!(chooser.receipt.bonus_tag, Some(expected_tag.clone()));

    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    let usd: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(usd.currency, PayCurrency::USD);
    let m12_usd = usd.plans.iter().find(|p| p.id == "m12").unwrap();
    assert_eq!(m12_usd.list_price_text.as_deref(), Some("$39.90"));
    assert_eq!(usd.receipt.list_amount_text.as_deref(), Some("$39.90"));

    rig.call("pay.pick_method", json!({ "method_id": "stars" }))
        .await;
    let xtr: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(xtr.currency, PayCurrency::XTR);
    assert_eq!(xtr.receipt.list_amount_text.as_deref(), Some("1990 ★"));

    rig.call("pay.set_recipient", json!({ "recipient": "gift" }))
        .await;
    let gift: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(gift.promo, None);
    let m12_gift = gift.plans.iter().find(|p| p.id == "m12").unwrap();
    assert_eq!(m12_gift.price_text, "1990 ★");
    assert_eq!(m12_gift.list_price_text, None);
    assert_eq!(m12_gift.promo_discount_pct, 0);
    assert_eq!(m12_gift.bonus_tag, None);
    assert_eq!(gift.amount_text, "1990 ★");
    assert_eq!(gift.receipt.amount_text, "1990 ★");
    assert_eq!(gift.receipt.list_amount_text, None);
    assert_eq!(gift.receipt.promo_discount_pct, 0);
    assert_eq!(gift.receipt.bonus_tag, None);

    rig.call("pay.open", json!({ "offer_id": "off-personal" }))
        .await;
    let offered: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(offered.offer_id.as_deref(), Some("off-personal"));
    assert_eq!(offered.promo, None);
    let m12_offer = offered.plans.iter().find(|p| p.id == "m12").unwrap();
    assert_eq!(m12_offer.price_text, "1990 ₽");
    assert_eq!(m12_offer.list_price_text.as_deref(), Some("3588 ₽"));
    assert_eq!(m12_offer.promo_discount_pct, 0);
    assert_eq!(m12_offer.bonus_tag, None);
    assert_eq!(offered.receipt.list_amount_text.as_deref(), Some("3588 ₽"));
    assert_eq!(offered.receipt.promo_discount_pct, 0);
    assert_eq!(offered.receipt.bonus_tag, None);
}

#[tokio::test]
async fn order_promo_bonus_deserializes_tag_and_fallback_days_variants() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/checkout" => {
                let mut order = order_payload(
                    "ord-promo-tag",
                    "pending",
                    "crypto_tg",
                    json!({ "type": "open", "url": "https://t.me/CryptoBot?start=promo", "alt": [] }),
                    None,
                );
                order["promo_discount_pct"] = json!(20);
                Reply::json(200, &order.to_string())
            }
            "/api/orders/ord-promo-tag" => {
                let mut order = order_payload(
                    "ord-promo-tag",
                    "granted",
                    "crypto_tg",
                    Value::Null,
                    None,
                );
                order["promo_discount_pct"] = json!(20);
                order["promo_bonus"] = json!({
                    "kind": "tag",
                    "slug": "frost-king",
                    "label": "Frost King",
                    "rarity": "legendary",
                    "gradient": "linear-gradient(90deg, #7dd3fc, #38bdf8)",
                    "style": "ice",
                    "case_name": "Winter Case",
                    "fallback_days": 14
                });
                Reply::json(200, &order.to_string())
            }
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m12" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    rig.call("pay.checkout", json!(null)).await;

    let pending: PayOrderView = rig.slice(ORDER_KEY);
    let pending_summary = pending.order.unwrap();
    assert_eq!(pending_summary.promo_discount_pct, Some(20));
    assert_eq!(pending_summary.promo_bonus, None);

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    let granted: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            v.phase == PayOrderPhase::Granted
        })
        .await;
    let summary = granted.order.unwrap();
    assert_eq!(summary.promo_discount_pct, Some(20));
    assert_eq!(
        summary.promo_bonus,
        Some(PayOrderPromoBonus {
            kind: "tag".into(),
            slug: Some("frost-king".into()),
            label: Some("Frost King".into()),
            rarity: Some("legendary".into()),
            gradient: Some("linear-gradient(90deg, #7dd3fc, #38bdf8)".into()),
            style: Some("ice".into()),
            case_name: "Winter Case".into(),
            fallback_days: 14,
        })
    );

    let fallback_rig = Rig::start(
        |hit| match route(hit) {
            "/api/checkout" => {
                let mut order = order_payload(
                    "ord-promo-fb",
                    "granted",
                    "crypto_tg",
                    Value::Null,
                    None,
                );
                order["promo_discount_pct"] = json!(25);
                order["promo_bonus"] = json!({
                    "kind": "fallback_days",
                    "case_name": "Winter Case",
                    "fallback_days": 14
                });
                Reply::json(200, &order.to_string())
            }
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    fallback_rig.sign_in().await;
    fallback_rig.call("pay.open", json!({})).await;
    fallback_rig
        .call("pay.pick_plan", json!({ "plan_id": "m12" }))
        .await;
    fallback_rig
        .call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    fallback_rig.call("pay.checkout", json!(null)).await;

    let order: PayOrderView = fallback_rig.slice(ORDER_KEY);
    assert_eq!(order.phase, PayOrderPhase::Granted);
    let summary = order.order.unwrap();
    assert_eq!(summary.promo_discount_pct, Some(25));
    assert_eq!(
        summary.promo_bonus,
        Some(PayOrderPromoBonus {
            kind: "fallback_days".into(),
            slug: None,
            label: None,
            rarity: None,
            gradient: None,
            style: None,
            case_name: "Winter Case".into(),
            fallback_days: 14,
        })
    );
}
