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
    CHOOSER_KEY, ORDER_KEY, ORDER_POLL_MS, PayChooserView, PayContinueMode, PayCurrency,
    PayMethodId, PayOrderPhase, PayOrderView, PayRenewal, PayStarStatus, PayStep,
    PaySubscriptionView, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

#[test]
fn renewal_deserializes_with_and_without_continue_plan() {
    let base = json!({
        "at": START_SECS + 86_400,
        "amount_minor": 19900,
        "currency": "RUB",
        "period_days": 30,
        "method": "sbp",
        "trial": false,
        "relink": true,
        "needs_confirm": false
    });
    let without: PayRenewal = serde_json::from_value(base).unwrap();
    assert!(without.continue_plan.is_none());

    for (mode_str, expected_mode, method_json, amount) in [
        ("rebind", PayContinueMode::Rebind, json!("sbp"), 0),
        ("bind_zero", PayContinueMode::BindZero, json!("sbp"), 0),
        (
            "prepay_extend",
            PayContinueMode::PrepayExtend,
            json!("card_ru"),
            19900,
        ),
        (
            "choose_method",
            PayContinueMode::ChooseMethod,
            Value::Null,
            0,
        ),
    ] {
        let raw = json!({
            "at": START_SECS + 86_400,
            "amount_minor": 19900,
            "currency": "RUB",
            "period_days": 30,
            "method": "card_ru",
            "trial": false,
            "relink": true,
            "needs_confirm": false,
            "continue": {
                "mode": mode_str,
                "method": method_json,
                "preserve_until": START_SECS + 86_400 * 10,
                "amount_minor": amount,
                "currency": "RUB"
            }
        });
        let parsed: PayRenewal = serde_json::from_value(raw).unwrap();
        let plan = parsed.continue_plan.unwrap();
        assert_eq!(plan.mode, expected_mode);
        assert_eq!(plan.amount_minor, amount);
        assert_eq!(plan.currency, PayCurrency::RUB);
    }
}

#[tokio::test]
async fn relink_status_exposes_formatted_continue_plan() {
    let preserve = START_SECS + 86_400 * 15;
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
                            "amount_minor": 19900,
                            "currency": "RUB",
                            "period_days": 30,
                            "method": "card_ru",
                            "trial": false,
                            "relink": true,
                            "needs_confirm": false,
                            "continue": {
                                "mode": "prepay_extend",
                                "method": "card_ru",
                                "preserve_until": preserve,
                                "amount_minor": 19900,
                                "currency": "RUB"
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
    rig.call("pay.open", json!({ "intent": "confirm" })).await;
    let sub = rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.status.is_some())
        .await;
    match sub.status.unwrap() {
        PayStarStatus::Relink { continue_plan, .. } => {
            let plan = continue_plan.unwrap();
            assert_eq!(plan.mode, PayContinueMode::PrepayExtend);
            assert_eq!(plan.method, Some(PayMethodId::CardRu));
            assert_eq!(plan.preserve_until, preserve);
            assert!(plan.amount_text.is_some());
        }
        other => panic!("unexpected status: {other:?}"),
    }
}

#[tokio::test]
async fn continue_subscription_bind_zero_drives_qr_order_to_granted() {
    let preserve = START_SECS + 86_400 * 12;
    let polls = Arc::new(AtomicUsize::new(0));
    let polls_h = polls.clone();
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
                            "amount_minor": 19900,
                            "currency": "RUB",
                            "period_days": 30,
                            "method": "sbp",
                            "trial": false,
                            "relink": true,
                            "needs_confirm": false,
                            "continue": {
                                "mode": "bind_zero",
                                "method": "sbp",
                                "preserve_until": preserve,
                                "amount_minor": 0,
                                "currency": "RUB"
                            }
                        }),
                        trial_available(),
                    )
                    .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/subscription/continue" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    bodies_h.lock().unwrap().push(body);
                    Reply::json(
                        200,
                        &order_payload(
                            "ord-cont-1",
                            "pending",
                            "sbp",
                            json!({ "type": "qr", "qr": "https://qr.test/cont" }),
                            None,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-cont-1" => {
                    let n = polls_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-cont-1",
                                "pending",
                                "sbp",
                                json!({ "type": "qr", "qr": "https://qr.test/cont" }),
                                None,
                            )
                            .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &order_payload("ord-cont-1", "granted", "sbp", Value::Null, None)
                                .to_string(),
                        )
                    }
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

    rig.call("pay.continue_subscription", json!({})).await;
    let chooser = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| v.step == PayStep::Pay)
        .await;
    assert_eq!(chooser.continue_until, Some(preserve));
    assert_eq!(
        bodies.lock().unwrap().as_slice(),
        &[json!({ "method": "sbp", "device_id": "dev-test-1" })]
    );

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    let order = rig
        .wait_slice::<PayOrderView>(ORDER_KEY, |v| v.phase == PayOrderPhase::Granted)
        .await;
    assert_eq!(order.phase, PayOrderPhase::Granted);
    let done = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| v.step == PayStep::Success)
        .await;
    assert_eq!(done.continue_until, None);
}

#[tokio::test]
async fn continue_subscription_choose_method_then_override_and_cancel() {
    let preserve = START_SECS + 86_400 * 20;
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
                            "amount_minor": 19900,
                            "currency": "RUB",
                            "period_days": 30,
                            "method": "card_ru",
                            "trial": false,
                            "relink": true,
                            "needs_confirm": false,
                            "continue": {
                                "mode": "choose_method",
                                "method": null,
                                "preserve_until": preserve,
                                "amount_minor": 0,
                                "currency": "RUB"
                            }
                        }),
                        trial_available(),
                    )
                    .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/subscription/continue" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    bodies_h.lock().unwrap().push(body);
                    Reply::json(
                        200,
                        &order_payload(
                            "ord-cont-2",
                            "pending",
                            "stars",
                            json!({ "type": "open", "url": "https://t.me/star_bot?start=1" }),
                            None,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-cont-2" => Reply::json(
                    200,
                    &order_payload(
                        "ord-cont-2",
                        "pending",
                        "stars",
                        json!({ "type": "open", "url": "https://t.me/star_bot?start=1" }),
                        None,
                    )
                    .to_string(),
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
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && v.renewal.is_some())
        .await;

    rig.call("pay.continue_subscription", json!({})).await;
    let overview = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| {
            v.step == PayStep::Overview && v.continue_until == Some(preserve)
        })
        .await;
    assert_eq!(overview.plan_id.as_deref(), Some("m1"));
    assert_eq!(overview.continue_until, Some(preserve));

    rig.call("pay.continue_subscription", json!({ "method_id": "stars" }))
        .await;
    let paying = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| v.step == PayStep::Pay)
        .await;
    assert_eq!(paying.continue_until, Some(preserve));
    assert_eq!(
        bodies.lock().unwrap().as_slice(),
        &[json!({ "method": "stars", "device_id": "dev-test-1" })]
    );

    rig.call("pay.checkout_cancel", Value::Null).await;
    let cancelled = rig
        .wait_slice::<PayChooserView>(CHOOSER_KEY, |v| v.step == PayStep::Method)
        .await;
    assert_eq!(cancelled.continue_until, None);
}
