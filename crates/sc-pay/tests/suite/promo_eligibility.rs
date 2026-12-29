use crate::common;

use common::fixtures::{not_found, plans_payload, standard};
use common::{Rig, START_SECS, route};
use sc_api::testing::Reply;
use sc_pay::{CHOOSER_KEY, PayChooserView};
use serde_json::{Value, json};

fn eligibility_plans_payload(applies_to_gifts: bool, applies_to_recurring: bool) -> Value {
    let mut payload = plans_payload();
    payload["promo"] = json!({
        "id": "promo-spring",
        "slug": "spring",
        "theme": "spring",
        "badge": { "ru": "-10%", "en": "-10%" },
        "title": { "ru": "Весенняя акция", "en": "Spring Sale" },
        "subtitle": { "ru": "Скидка", "en": "Discount" },
        "starts_at": START_SECS - 3600,
        "ends_at": START_SECS + 86_400,
        "applies_to_gifts": applies_to_gifts,
        "applies_to_recurring": applies_to_recurring
    });
    let plans = payload["plans"].as_array_mut().unwrap();
    plans[0]["price"] = json!({ "RUB": 269, "USD": 359, "XTR": 179 });
    plans[0]["list_price"] = json!({ "RUB": 299, "USD": 399, "XTR": 199 });
    plans[0]["promo_discount_pct"] = json!(10);
    plans[0]["savings_pct"] = json!(10);

    plans[1]["price"] = json!({ "RUB": 679, "USD": 899, "XTR": 449 });
    plans[1]["list_price"] = json!({ "RUB": 799, "USD": 999, "XTR": 499 });
    plans[1]["promo_discount_pct"] = json!(15);
    plans[1]["savings_pct"] = json!(24);

    plans[2]["price"] = json!({ "RUB": 1990, "USD": 2690, "XTR": 1340 });
    plans[2]["list_price"] = json!({ "RUB": 2489, "USD": 3190, "XTR": 1590 });
    plans[2]["promo_discount_pct"] = json!(20);
    plans[2]["savings_pct"] = json!(45);
    plans[2]["bonus_tag"] = json!({
        "case_id": "spring-case",
        "case_name": "Spring Case",
        "min_rarity": "rare",
        "max_rarity": "legendary",
        "fallback_days": 14
    });

    for method in payload["methods"].as_array_mut().unwrap() {
        if method["id"] == "stars" {
            method["renew_plans"] = json!(["m1"]);
        }
    }
    payload
}

#[tokio::test]
async fn gift_without_applies_to_gifts_uses_full_list_price_and_trial_uses_list_price() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/plans" => Reply::json(200, &eligibility_plans_payload(false, false).to_string()),
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let self_view: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(self_view.trial_amount_text, "299 ₽");
    assert_eq!(self_view.amount_text, "1990 ₽");
    assert_eq!(
        self_view.receipt.list_amount_text.as_deref(),
        Some("2489 ₽")
    );

    rig.call("pay.set_recipient", json!({ "recipient": "gift" }))
        .await;
    let gift: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(gift.promo, None);
    assert_eq!(gift.amount_text, "2489 ₽");
    assert_eq!(gift.receipt.amount_text, "2489 ₽");
    assert_eq!(gift.receipt.list_amount_text, None);
    assert_eq!(gift.receipt.promo_discount_pct, 0);
    assert_eq!(gift.receipt.bonus_tag, None);

    let m1 = gift.plans.iter().find(|p| p.id == "m1").unwrap();
    assert_eq!(m1.price_text, "299 ₽");
    assert_eq!(m1.list_price_text, None);
    assert_eq!(m1.promo_discount_pct, 0);
    assert_eq!(m1.savings_pct, 0);

    let m3 = gift.plans.iter().find(|p| p.id == "m3").unwrap();
    assert_eq!(m3.price_text, "799 ₽");
    assert_eq!(m3.list_price_text, None);
    assert_eq!(m3.promo_discount_pct, 0);
    assert_eq!(m3.savings_pct, 11);

    let m12 = gift.plans.iter().find(|p| p.id == "m12").unwrap();
    assert_eq!(m12.price_text, "2489 ₽");
    assert_eq!(m12.list_price_text, None);
    assert_eq!(m12.promo_discount_pct, 0);
    assert_eq!(m12.savings_pct, 31);
    assert_eq!(m12.bonus_tag, None);
}

#[tokio::test]
async fn gift_with_applies_to_gifts_keeps_promo_price_and_banner_without_bonus_tag() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/plans" => Reply::json(200, &eligibility_plans_payload(true, false).to_string()),
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.set_recipient", json!({ "recipient": "gift" }))
        .await;

    let gift: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(gift.promo.is_some());
    assert_eq!(gift.amount_text, "1990 ₽");
    assert_eq!(gift.receipt.amount_text, "1990 ₽");
    assert_eq!(gift.receipt.list_amount_text.as_deref(), Some("2489 ₽"));
    assert_eq!(gift.receipt.promo_discount_pct, 20);
    assert_eq!(gift.receipt.bonus_tag, None);
}

#[tokio::test]
async fn recurring_m1_on_stars_or_non_recurring_promo_uses_list_price_while_once_uses_promo() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/plans" => Reply::json(200, &eligibility_plans_payload(false, false).to_string()),
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "stars" }))
        .await;

    let stars_rec: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(stars_rec.recurring);
    assert_eq!(stars_rec.amount_text, "199 ★");
    assert_eq!(stars_rec.receipt.amount_text, "199 ★");
    assert_eq!(stars_rec.receipt.list_amount_text, None);
    assert_eq!(stars_rec.receipt.promo_discount_pct, 0);
    let m1_rec = stars_rec.plans.iter().find(|p| p.id == "m1").unwrap();
    assert_eq!(m1_rec.price_text, "199 ★");
    assert_eq!(m1_rec.list_price_text, None);
    assert_eq!(m1_rec.promo_discount_pct, 0);
    assert_eq!(m1_rec.savings_pct, 0);

    rig.call("pay.set_renew", json!({ "renew": false })).await;
    let stars_once: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(!stars_once.recurring);
    assert_eq!(stars_once.amount_text, "179 ★");
    assert_eq!(stars_once.receipt.amount_text, "179 ★");
    assert_eq!(
        stars_once.receipt.list_amount_text.as_deref(),
        Some("199 ★")
    );
    assert_eq!(stars_once.receipt.promo_discount_pct, 10);

    rig.call("pay.set_renew", json!({ "renew": true })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    let sbp_rec: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(sbp_rec.recurring);
    assert_eq!(sbp_rec.amount_text, "299 ₽");
    assert_eq!(sbp_rec.receipt.amount_text, "299 ₽");
    assert_eq!(sbp_rec.receipt.list_amount_text, None);
    assert_eq!(sbp_rec.receipt.promo_discount_pct, 0);
    let m1_sbp_rec = sbp_rec.plans.iter().find(|p| p.id == "m1").unwrap();
    assert_eq!(m1_sbp_rec.savings_pct, 0);

    rig.call("pay.set_renew", json!({ "renew": false })).await;
    let sbp_once: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(!sbp_once.recurring);
    assert_eq!(sbp_once.amount_text, "269 ₽");
    assert_eq!(sbp_once.receipt.amount_text, "269 ₽");
    assert_eq!(sbp_once.receipt.list_amount_text.as_deref(), Some("299 ₽"));
    assert_eq!(sbp_once.receipt.promo_discount_pct, 10);
}

#[tokio::test]
async fn recurring_promo_applies_when_method_supports_renew_offers_except_stars() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/plans" => {
                let mut payload = eligibility_plans_payload(false, true);
                for method in payload["methods"].as_array_mut().unwrap() {
                    if method["id"] == "sbp" || method["id"] == "stars" {
                        method["renew_offers"] = json!(true);
                    }
                }
                Reply::json(200, &payload.to_string())
            }
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;

    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    let sbp_rec: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(sbp_rec.recurring);
    assert_eq!(sbp_rec.amount_text, "269 ₽");
    assert_eq!(sbp_rec.receipt.list_amount_text.as_deref(), Some("299 ₽"));
    assert_eq!(sbp_rec.receipt.promo_discount_pct, 10);

    rig.call("pay.pick_method", json!({ "method_id": "stars" }))
        .await;
    let stars_rec: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(stars_rec.recurring);
    assert_eq!(stars_rec.amount_text, "199 ★");
    assert_eq!(stars_rec.receipt.list_amount_text, None);
    assert_eq!(stars_rec.receipt.promo_discount_pct, 0);
}
