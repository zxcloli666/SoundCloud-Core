use crate::common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, order_payload, plans_payload, shared_none_payload, subscription_payload,
    trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, ORDER_KEY, PayChooserView, PayOrderPhase, PayOrderView, PayPausedRenewal,
    PayRenewal, PayStep, PaySubscriptionView, PayTierId, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

#[tokio::test]
async fn shared_tiers_and_multi_month_plans_support_recurring_with_plan_period_days() {
    let rig = Rig::start(
        |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => {
                    let mut p = plans_payload();
                    for m in p["methods"].as_array_mut().unwrap() {
                        if m["id"] == "sbp" || m["id"] == "card_ru" {
                            m["period_days"] = json!(30);
                        }
                    }
                    Reply::json(200, &p.to_string())
                }
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("linked", "linked").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    rig.call("pay.pick_plan", json!({ "plan_id": "m3" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    let m3: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(m3.renew_available);
    assert!(m3.recurring);
    assert_eq!(m3.period_days, 90);
    assert_eq!(
        m3.receipt.next_renew_at,
        Some((START_SECS / 86_400 + 90) * 86_400)
    );

    rig.call("pay.pick_plan", json!({ "plan_id": "m12" })).await;
    let m12: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(m12.renew_available);
    assert!(m12.recurring);
    assert_eq!(m12.period_days, 365);
    assert_eq!(
        m12.receipt.next_renew_at,
        Some((START_SECS / 86_400 + 365) * 86_400)
    );

    rig.call("pay.set_tier", json!({ "tier": "duo" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    let duo_m12: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(duo_m12.tier, PayTierId::Duo);
    assert_eq!(duo_m12.plan_id.as_deref(), Some("m12"));
    assert!(duo_m12.renew_available);
    assert!(duo_m12.recurring);
    assert_eq!(duo_m12.period_days, 365);

    rig.call("pay.set_tier", json!({ "tier": "family" })).await;
    let fam: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(fam.tier, PayTierId::Family);
    assert_eq!(fam.plan_id.as_deref(), Some("m1"));
    assert!(fam.renew_available);
    assert!(fam.recurring);
    assert_eq!(fam.period_days, 30);
}

#[tokio::test]
async fn confirm_renewal_preserves_shared_tier_and_plan_id() {
    let bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let bodies_h = bodies.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(
                        true,
                        json!({
                            "at": START_SECS + 86_400,
                            "amount_minor": 369000,
                            "currency": "RUB",
                            "period_days": 365,
                            "method": "card_ru",
                            "trial": false,
                            "relink": false,
                            "needs_confirm": true,
                            "tier": "duo",
                            "plan_id": "m12"
                        }),
                        trial_available(),
                    )
                    .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("linked", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    bodies_h.lock().unwrap().push(body);
                    Reply::json(
                        200,
                        &order_payload("ord-conf-duo", "granted", "card_ru", Value::Null, None)
                            .to_string(),
                    )
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && v.renewal.is_some())
        .await;

    rig.call("pay.confirm_renewal", Value::Null).await;
    rig.wait_slice::<PayOrderView>(ORDER_KEY, |v| v.phase == PayOrderPhase::Granted)
        .await;

    let sent = bodies.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["plan_id"], "m12");
    assert_eq!(sent[0]["tier"], "duo");
    assert_eq!(sent[0]["recurring"], true);
}

#[tokio::test]
async fn continue_choose_method_preserves_tier_and_plan_id() {
    let preserve = START_SECS + 86_400 * 14;
    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(
                        true,
                        json!({
                            "at": START_SECS + 86_400,
                            "amount_minor": 369000,
                            "currency": "RUB",
                            "period_days": 365,
                            "method": "card_ru",
                            "trial": false,
                            "relink": true,
                            "needs_confirm": false,
                            "tier": "duo",
                            "plan_id": "m12",
                            "continue": {
                                "mode": "choose_method",
                                "method": null,
                                "preserve_until": preserve,
                                "amount_minor": 0,
                                "currency": "RUB",
                                "tier": "duo",
                                "plan_id": "m12"
                            }
                        }),
                        trial_available(),
                    )
                    .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && v.renewal.is_some())
        .await;

    rig.call("pay.continue_subscription", json!({})).await;
    let chooser = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| {
            v.step == PayStep::Overview && v.continue_until == Some(preserve)
        })
        .await;
    assert_eq!(chooser.tier, PayTierId::Duo);
    assert_eq!(chooser.plan_id.as_deref(), Some("m12"));
}

#[tokio::test]
async fn paused_renewal_deserializes_and_solo_purchase_refreshes_shared_for_owner() {
    let shared_hits = Arc::new(AtomicUsize::new(0));
    let shared_hits_h = shared_hits.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => {
                    let mut sub = subscription_payload(true, Value::Null, trial_available());
                    sub["paused_renewal"] = json!({
                        "tier": "solo",
                        "plan_id": "m3",
                        "method": "sbp",
                        "period_days": 90,
                        "remaining_days": 18
                    });
                    Reply::json(200, &sub.to_string())
                }
                "/api/binds" => Reply::json(200, &binds_payload("linked", "linked").to_string()),
                "/api/shared" => {
                    shared_hits_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &json!({
                            "role": "owner",
                            "owner": {
                                "tier": "duo",
                                "seats": 1,
                                "ends_at": START_SECS + 30 * 86_400,
                                "invite_code": "JOIN-TEST-1",
                                "members": []
                            },
                            "member_of": null
                        })
                        .to_string(),
                    )
                }
                "/api/checkout" => Reply::json(
                    200,
                    &order_payload("ord-solo-1", "granted", "sbp", Value::Null, None).to_string(),
                ),
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    let sub = rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| {
            v.loaded && v.paused_renewal.is_some()
        })
        .await;
    assert_eq!(
        sub.paused_renewal,
        Some(PayPausedRenewal {
            tier: PayTierId::Solo,
            plan_id: Some("m3".to_string()),
            method: "sbp".to_string(),
            period_days: 90,
            remaining_days: 18,
        })
    );

    let before_shared = shared_hits.load(Ordering::SeqCst);
    rig.call("pay.set_step", json!({ "step": "overview" }))
        .await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.checkout", Value::Null).await;
    rig.wait_slice::<PayOrderView>(ORDER_KEY, |v| v.phase == PayOrderPhase::Granted)
        .await;

    assert!(shared_hits.load(Ordering::SeqCst) > before_shared);
}

#[test]
fn renewal_defaults_tier_and_plan_id_when_omitted() {
    let raw = json!({
        "at": START_SECS + 86_400,
        "amount_minor": 19900,
        "currency": "RUB",
        "period_days": 30,
        "method": "sbp",
        "trial": false,
        "relink": false,
        "needs_confirm": false
    });
    let parsed: PayRenewal = serde_json::from_value(raw).unwrap();
    assert_eq!(parsed.tier, PayTierId::Solo);
    assert_eq!(parsed.plan_id, None);
}
