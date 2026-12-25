use crate::common;

use common::fixtures::{
    binds_payload, plans_payload, shared_none_payload, subscription_payload, trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::{Hit, Reply};
use sc_pay::{
    BINDS_KEY, CHOOSER_KEY, DEFAULT_BOOSTY_URL, PLANS_KEY, PayChooserView, PayCurrency,
    PayMethodId, PayOrderFailure, PayPlansView, PayRecipient, PayStep, PaySubscriptionView,
    PayTierId, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

fn standard_handler(hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or("");
    match path {
        "/api/plans" => Reply::json(200, &plans_payload().to_string()),
        "/api/me/subscription" => Reply::json(
            200,
            &subscription_payload(false, Value::Null, trial_available()).to_string(),
        ),
        "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
        "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
        "/api/shared/preview" => Reply::json(
            200,
            &json!({
                "tier": "duo",
                "from_personal_days": 7,
                "from_plan_days": 365,
                "carry_days": 0,
                "ends_at": START_SECS + 372 * 86_400
            })
            .to_string(),
        ),
        _ => Reply::json(404, r#"{"message":"not_found"}"#),
    }
}

#[tokio::test]
async fn plans_chooser_formatting_headers_and_boosty_opener() {
    let rig = Rig::start(standard_handler, vec![], None).await;
    rig.sign_in().await;

    rig.call("pay.open", json!({})).await;

    let plans: PayPlansView = rig.slice(PLANS_KEY);
    assert!(plans.loaded);
    assert!(plans.runner_supported);
    assert_eq!(plans.plans.len(), 3);
    assert_eq!(plans.shared.len(), 2);

    let hits = rig.pay_server.hits();
    let sub_hit = hits
        .iter()
        .find(|h| h.path.starts_with("/api/me/subscription"))
        .unwrap();
    assert_eq!(sub_hit.path, "/api/me/subscription?device_id=dev-test-1");
    assert_eq!(sub_hit.header("x-session-id"), Some("sess-1"));
    assert_eq!(sub_hit.header("x-app-version"), Some("9.1.0"));
    assert_eq!(
        sub_hit.header("x-pay-caps"),
        Some("runner=3; flows=open,qr,card_form,confirm,script")
    );

    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.step, PayStep::Overview);
    assert_eq!(chooser.plan_id.as_deref(), Some("m12"));
    assert_eq!(chooser.currency, PayCurrency::RUB);
    assert_eq!(chooser.amount_text, "2390 ₽");

    rig.call("pay.pick_method", json!({ "method_id": "stars" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.currency, PayCurrency::XTR);
    assert_eq!(chooser.amount_text, "1590 ★");
    assert_eq!(chooser.receipt.amount_text, "1590 ★");

    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.currency, PayCurrency::USD);
    assert_eq!(chooser.amount_text, "$31.90");

    rig.call("pay.pick_plan", json!({ "plan_id": "m3" })).await;
    rig.call("pay.set_tier", json!({ "tier": "duo" })).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.tier, PayTierId::Duo);
    assert_eq!(chooser.plan_id.as_deref(), Some("m12"));
    let duo_tier = chooser
        .tiers
        .iter()
        .find(|t| t.id == PayTierId::Duo)
        .unwrap();
    assert_eq!(duo_tier.people, 2);
    assert!(duo_tier.save_pct > 0);

    rig.call("pay.set_tier", json!({ "tier": "solo" })).await;
    rig.call("pay.set_recipient", json!({ "recipient": "gift" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.recipient, PayRecipient::Gift);
    assert!(chooser.receipt.is_gift);
    assert!(
        chooser
            .methods
            .iter()
            .all(|m| m.id != PayMethodId::CardIntl)
    );

    rig.call("pay.set_recipient", json!({ "recipient": "self_pass" }))
        .await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(chooser.renew_available);
    assert!(chooser.recurring);
    assert!(chooser.needs_link);
    assert!(chooser.receipt.next_renew_at.is_some());

    rig.call("pay.set_renew", json!({ "renew": false })).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(!chooser.recurring);
    assert!(!chooser.needs_link);

    rig.call("pay.set_renew", json!({ "renew": true })).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(chooser.recurring);
    assert!(chooser.needs_link);
    assert!(chooser.receipt.next_renew_at.is_some());

    rig.call("pay.open_boosty", json!(null)).await;
    assert_eq!(rig.opener.urls(), vec![DEFAULT_BOOSTY_URL.to_string()]);
}

#[tokio::test]
async fn api_two_marker_is_enforced_and_slices_stay_stable_without_changes() {
    let rig = Rig::start(standard_handler, vec![], None).await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let plans_v = rig.version(PLANS_KEY);
    let sub_v = rig.version(SUBSCRIPTION_KEY);
    let binds_v = rig.version(BINDS_KEY);
    let chooser_v = rig.version(CHOOSER_KEY);

    rig.call("pay.pick_plan", json!({ "plan_id": "m12" })).await;
    assert_eq!(rig.version(CHOOSER_KEY), chooser_v);

    rig.call("pay.refresh_plans", json!(null)).await;
    assert_eq!(rig.version(CHOOSER_KEY), chooser_v);
    assert!(rig.version(PLANS_KEY) > plans_v);

    let sub_before: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    rig.call("pay.refresh_subscription", json!(null)).await;
    let sub_after: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert_eq!(sub_before, sub_after);
    assert!(rig.version(SUBSCRIPTION_KEY) > sub_v);
    assert!(rig.version(BINDS_KEY) >= binds_v);

    rig.call("auth.logout", json!(null)).await;
    let sub: PaySubscriptionView = rig
        .wait_slice(SUBSCRIPTION_KEY, |s: &PaySubscriptionView| !s.loaded)
        .await;
    assert!(!sub.premium);

    let bad_rig = Rig::start(
        |hit| {
            if hit.path == "/api/plans" {
                Reply::json(200, r#"{"plans":[],"shared":[],"methods":[]}"#)
            } else {
                Reply::json(200, "{}")
            }
        },
        vec![],
        None,
    )
    .await;
    bad_rig.call("pay.refresh_plans", json!(null)).await;
    let plans: PayPlansView = bad_rig.slice(PLANS_KEY);
    assert_eq!(plans.error, Some(PayOrderFailure::Shape));
}

#[tokio::test]
async fn chooser_back_navigation_trial_formatting_and_step_loads() {
    let rig = Rig::start(
        |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/me/gifts" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "gifts": [
                            {
                                "order_id": "gift-1",
                                "plan_id": "m1",
                                "period_days": 30,
                                "code": "STAR-GIFT-1111-2222-3333",
                                "created_at": START_SECS,
                                "redeemed": false,
                                "redeemed_at": Value::Null
                            }
                        ]
                    })
                    .to_string(),
                ),
                "/api/me/referral" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "code": "REF777",
                        "invited": 1,
                        "days_earned": 7,
                        "bonus_days": 7,
                        "cap": 10
                    })
                    .to_string(),
                ),
                _ => standard_handler(hit),
            }
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(chooser.buying);
    assert_eq!(chooser.back_step, None);
    assert_eq!(chooser.trial_zero_text, "0 ₽");
    assert!(chooser.trial_next_at.is_some());

    rig.call("pay.set_step", json!({ "step": "trial" })).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(chooser.buying);
    assert_eq!(chooser.back_step, Some(PayStep::Overview));

    rig.call("pay.back", json!(null)).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.step, PayStep::Overview);

    rig.call("pay.set_step", json!({ "step": "gifts" })).await;
    let growth: sc_pay::PayGrowthView = rig
        .wait_slice(sc_pay::GROWTH_KEY, |g: &sc_pay::PayGrowthView| {
            !g.gifts.is_empty()
        })
        .await;
    assert_eq!(growth.gifts[0].code, "STAR-GIFT-1111-2222-3333");
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(!chooser.buying);
    assert_eq!(chooser.back_step, Some(PayStep::Overview));

    rig.call("pay.set_step", json!({ "step": "invite" })).await;
    let growth: sc_pay::PayGrowthView = rig
        .wait_slice(sc_pay::GROWTH_KEY, |g: &sc_pay::PayGrowthView| {
            g.referral.is_some()
        })
        .await;
    assert_eq!(growth.referral.unwrap().code, "REF777");

    rig.call("pay.back", json!(null)).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.step, PayStep::Overview);
}
