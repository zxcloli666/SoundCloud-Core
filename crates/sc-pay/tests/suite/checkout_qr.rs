use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::Rig;
use common::fixtures::{
    binds_payload, order_payload, plans_payload, shared_none_payload, subscription_payload,
    trial_available,
};
use sc_api::testing::{Gate, Reply};
use sc_pay::{
    CHOOSER_KEY, ORDER_KEY, ORDER_POLL_MS, PayChooserView, PayOrderActionView, PayOrderFailure,
    PayOrderPhase, PayOrderView, PayStep, PaySubscriptionView, QR_REFRESH_CAP, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

#[tokio::test]
async fn sbp_qr_checkout_polls_to_granted_and_refreshes_premium() {
    let polls = Arc::new(AtomicUsize::new(0));
    let granted = Arc::new(AtomicBool::new(false));
    let gate = Gate::closed();

    let polls_h = polls.clone();
    let granted_h = granted.clone();
    let gate_h = gate.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => {
                    let prem = granted_h.load(Ordering::SeqCst);
                    Reply::json(
                        200,
                        &subscription_payload(prem, Value::Null, trial_available()).to_string(),
                    )
                }
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => Reply::json(
                    200,
                    &order_payload(
                        "ord-qr-1",
                        "pending",
                        "sbp",
                        json!({ "type": "qr", "qr": "https://qr.nspk.ru/pay1", "url": "https://qr.nspk.ru/pay1" }),
                        None,
                    )
                    .to_string(),
                ),
                "/api/orders/ord-qr-1" => {
                    let n = polls_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-qr-1",
                                "pending",
                                "sbp",
                                json!({ "type": "qr", "qr": "https://qr.nspk.ru/pay1", "url": "https://qr.nspk.ru/pay1" }),
                                None,
                            )
                            .to_string(),
                        )
                    } else {
                        granted_h.store(true, Ordering::SeqCst);
                        Reply::json(
                            200,
                            &order_payload("ord-qr-1", "granted", "sbp", Value::Null, None)
                                .to_string(),
                        )
                        .until(&gate_h)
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
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;

    let view: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(view.phase, PayOrderPhase::Waiting);
    match &view.action {
        Some(PayOrderActionView::Qr {
            payload,
            matrix,
            url,
            ..
        }) => {
            assert_eq!(payload, "https://qr.nspk.ru/pay1");
            assert!(matrix.as_ref().is_some_and(|m| m.size >= 21));
            assert_eq!(url.as_deref(), Some("https://qr.nspk.ru/pay1"));
        }
        other => panic!("expected qr action, got {other:?}"),
    }

    rig.call(
        "pay.open_checkout_url",
        json!({ "url": "https://qr.nspk.ru/pay1" }),
    )
    .await;
    assert_eq!(rig.opener.urls(), vec!["https://qr.nspk.ru/pay1"]);
    assert!(
        rig.app
            .dispatch(
                "pay.open_checkout_url",
                json!({ "url": "https://evil.test" })
            )
            .await
            .is_err()
    );

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.clock.advance(ORDER_POLL_MS);
    gate.open();

    let order: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Granted
        })
        .await;
    assert_eq!(order.order.as_ref().unwrap().order_id, "ord-qr-1");

    rig.wait_auth_premium(true).await;

    let sub: PaySubscriptionView = rig
        .wait_slice(SUBSCRIPTION_KEY, |s: &PaySubscriptionView| s.premium)
        .await;
    assert!(sub.premium);

    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.step, PayStep::Success);
}

#[tokio::test]
async fn qr_auto_refreshes_on_expired_up_to_cap_and_stops_on_aborted() {
    let checkouts = Arc::new(AtomicUsize::new(0));
    let checkouts_h = checkouts.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => {
                    let n = checkouts_h.fetch_add(1, Ordering::SeqCst) + 1;
                    let id = format!("ord-exp-{n}");
                    Reply::json(
                        200,
                        &order_payload(
                            &id,
                            "pending",
                            "sbp",
                            json!({ "type": "qr", "qr": format!("https://qr.nspk.ru/{id}"), "url": null }),
                            None,
                        )
                        .to_string(),
                    )
                }
                p if p.starts_with("/api/orders/ord-exp-") => {
                    let id = p.trim_start_matches("/api/orders/");
                    Reply::json(
                        200,
                        &order_payload(id, "expired", "sbp", Value::Null, Some("expired"))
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
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;

    for expected_refresh in 1..=QR_REFRESH_CAP {
        rig.clock.wait_sleep(ORDER_POLL_MS).await;
        rig.clock.advance(ORDER_POLL_MS);
        rig.wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Waiting && o.qr_refreshes == expected_refresh
        })
        .await;
    }

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    let final_order: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Failed
        })
        .await;
    assert_eq!(final_order.failure, Some(PayOrderFailure::Expired));
    assert_eq!(
        checkouts.load(Ordering::SeqCst),
        (QR_REFRESH_CAP as usize) + 1
    );

    let abort_checkouts = Arc::new(AtomicUsize::new(0));
    let abort_h = abort_checkouts.clone();
    let abort_rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => {
                    abort_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &order_payload(
                            "ord-abort-1",
                            "pending",
                            "sbp",
                            json!({ "type": "qr", "qr": "https://qr.nspk.ru/abort", "url": null }),
                            None,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-abort-1" => Reply::json(
                    200,
                    &order_payload("ord-abort-1", "failed", "sbp", Value::Null, Some("aborted"))
                        .to_string(),
                ),
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;
    abort_rig.sign_in().await;
    abort_rig.call("pay.open", json!({})).await;
    abort_rig
        .call("pay.pick_plan", json!({ "plan_id": "m1" }))
        .await;
    abort_rig
        .call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    abort_rig
        .call("pay.set_renew", json!({ "renew": false }))
        .await;
    abort_rig.call("pay.checkout", json!(null)).await;
    abort_rig.clock.wait_sleep(ORDER_POLL_MS).await;
    abort_rig.clock.advance(ORDER_POLL_MS);
    let aborted: PayOrderView = abort_rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Failed
        })
        .await;
    assert_eq!(aborted.failure, Some(PayOrderFailure::Aborted));
    assert_eq!(abort_checkouts.load(Ordering::SeqCst), 1);
}
