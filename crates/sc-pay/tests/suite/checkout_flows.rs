use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, confirm_bundle, order_payload, plans_payload, shared_none_payload,
    subscription_payload, trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::Reply;
use sc_pay::testing::FakeWindowAction;
use sc_pay::{
    ORDER_KEY, ORDER_POLL_MS, PayConfirmState, PayOrderActionView, PayOrderFailure, PayOrderPhase,
    PayOrderView,
};
use serde_json::{Value, json};

#[tokio::test]
async fn open_checkout_failed_cancel_and_confirm_window_flow() {
    let polls = Arc::new(AtomicUsize::new(0));
    let polls_h = polls.clone();
    let mode = Arc::new(AtomicUsize::new(0));
    let mode_h = mode.clone();
    let bundle = confirm_bundle();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("linked", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => match mode_h.load(Ordering::SeqCst) {
                    0 => Reply::json(
                        200,
                        &order_payload(
                            "ord-open-1",
                            "pending",
                            "crypto_tg",
                            json!({
                                "type": "open",
                                "url": "https://t.me/CryptoBot?start=1",
                                "alt": [{ "kind": "mini", "url": "https://t.me/CryptoBot/app?start=1" }]
                            }),
                            None,
                        )
                        .to_string(),
                    ),
                    1 => Reply::json(
                        200,
                        &order_payload(
                            "ord-relink-1",
                            "failed",
                            "card_ru",
                            Value::Null,
                            Some("relink"),
                        )
                        .to_string(),
                    ),
                    _ => Reply::json(
                        200,
                        &order_payload(
                            "ord-confirm-1",
                            "pending",
                            "card_ru",
                            json!({
                                "type": "confirm",
                                "url": "https://acq.test/3ds-confirm",
                                "bundle": bundle
                            }),
                            None,
                        )
                        .to_string(),
                    ),
                },
                "/api/orders/ord-open-1" => Reply::json(
                    200,
                    &order_payload(
                        "ord-open-1",
                        "failed",
                        "crypto_tg",
                        Value::Null,
                        Some("declined"),
                    )
                    .to_string(),
                ),
                "/api/orders/ord-confirm-1" => {
                    let n = polls_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-confirm-1",
                                "pending",
                                "card_ru",
                                json!({
                                    "type": "confirm",
                                    "url": "https://acq.test/3ds-confirm",
                                    "bundle": bundle
                                }),
                                None,
                            )
                            .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &order_payload("ord-confirm-1", "granted", "card_ru", Value::Null, None)
                                .to_string(),
                        )
                    }
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![
            FakeWindowAction::Close,
            FakeWindowAction::Navigate(vec!["https://pay.scnative.dev/done".to_string()]),
        ],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    rig.call("pay.checkout", json!(null)).await;

    assert_eq!(rig.opener.urls(), vec!["https://t.me/CryptoBot?start=1"]);
    rig.call(
        "pay.open_checkout_url",
        json!({ "url": "https://t.me/CryptoBot/app?start=1" }),
    )
    .await;
    assert_eq!(rig.opener.urls().len(), 2);

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    let failed: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Failed
        })
        .await;
    assert_eq!(failed.failure, Some(PayOrderFailure::Declined));

    rig.call("pay.checkout_cancel", json!(null)).await;
    let idle: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(idle.phase, PayOrderPhase::Idle);

    mode.store(1, Ordering::SeqCst);
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": true })).await;
    rig.call("pay.checkout", json!(null)).await;
    let relink: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(relink.failure, Some(PayOrderFailure::Relink));
    assert!(relink.relink);

    mode.store(2, Ordering::SeqCst);
    rig.call("pay.checkout_retry", json!(null)).await;

    rig.window.wait_open().await;
    assert_eq!(rig.window.opened(), vec!["https://acq.test/3ds-confirm"]);

    rig.wait_slice(ORDER_KEY, |o: &PayOrderView| {
        matches!(
            o.action,
            Some(PayOrderActionView::Confirm {
                state: PayConfirmState::Closed,
                ..
            })
        )
    })
    .await;

    rig.call("pay.confirm_reopen", json!(null)).await;
    rig.wait_slice(ORDER_KEY, |o: &PayOrderView| {
        matches!(
            o.action,
            Some(PayOrderActionView::Confirm {
                state: PayConfirmState::Closed,
                ..
            })
        ) && rig.window.opened().len() == 2
    })
    .await;

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.clock.advance(ORDER_POLL_MS);

    let done: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Granted
        })
        .await;
    assert_eq!(
        done.order.as_ref().unwrap().expires_at,
        Some(START_SECS + 300)
    );
    assert!(rig.window.close_count() >= 1);
    rig.wait_auth_premium(true).await;
}
