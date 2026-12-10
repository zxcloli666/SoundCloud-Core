use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::fixtures::{binds_payload, not_found, open_order, order_payload, standard};
use common::{Rig, START_SECS, route};
use sc_api::testing::{Gate, Reply};
use sc_pay::{CHOOSER_KEY, ORDER_KEY, PayChooserView, PayOrderPhase, PayOrderView, SBP_POLL_MS};
use serde_json::{Value, json};

async fn ready_for_crypto(rig: &Rig) {
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
}

#[tokio::test]
async fn double_click_makes_one_order() {
    let gate = Gate::closed();
    let held = gate.clone();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => Reply::json(
                    200,
                    &open_order("ord-1", "https://t.me/CryptoBot?start=1", json!([])).to_string(),
                )
                .until(&held),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    ready_for_crypto(&rig).await;

    let first = rig.call("pay.checkout", json!(null));
    let second = async {
        rig.call("pay.checkout", json!(null)).await;
        gate.open();
    };
    tokio::join!(first, second);

    assert_eq!(rig.pay_server.count("/api/checkout"), 1);
    let order: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(order.phase, PayOrderPhase::Waiting);
}

#[tokio::test]
async fn cancel_during_checkout_lets_the_user_pay_again() {
    let gate = Gate::closed();
    let held = gate.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => {
                    if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        Reply::json(
                            200,
                            &open_order("ord-1", "https://t.me/CryptoBot?start=1", json!([]))
                                .to_string(),
                        )
                        .until(&held)
                    } else {
                        Reply::json(
                            200,
                            &open_order("ord-2", "https://t.me/CryptoBot?start=2", json!([]))
                                .to_string(),
                        )
                    }
                }
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    ready_for_crypto(&rig).await;

    let first = rig.call("pay.checkout", json!(null));
    let cancel = async {
        rig.call("pay.checkout_cancel", json!(null)).await;
        let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
        assert!(!chooser.paying);
        gate.open();
    };
    tokio::join!(first, cancel);

    let idle: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(idle.phase, PayOrderPhase::Idle);
    assert!(rig.opener.urls().is_empty());

    rig.call("pay.checkout", json!(null)).await;
    let order: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(order.order.unwrap().order_id, "ord-2");
    assert_eq!(rig.pay_server.count("/api/checkout"), 2);
}

#[tokio::test]
async fn linking_for_checkout_places_exactly_one_order() {
    let linked = Arc::new(AtomicBool::new(false));
    let flag = linked.clone();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            match path {
                "/api/binds" if flag.load(Ordering::SeqCst) => {
                    Reply::json(500, r#"{"message":"boom"}"#)
                }
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/binds/start" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "state": "open",
                        "session_id": 5,
                        "method": "sbp",
                        "flow": "qr",
                        "expires_at": START_SECS + 300,
                        "qr": { "uri": "https://qr.nspk.ru/bind-5", "png": "" }
                    })
                    .to_string(),
                ),
                "/api/binds/step" => {
                    flag.store(true, Ordering::SeqCst);
                    Reply::json(200, r#"{"api":2,"state":"linked"}"#)
                }
                "/api/checkout" => Reply::json(
                    200,
                    &order_payload("ord-s1", "pending", "sbp", Value::Null, None).to_string(),
                ),
                _ => standard(path).unwrap_or_else(not_found),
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
    rig.call("pay.set_renew", json!({ "renew": true })).await;
    rig.call("pay.checkout", json!(null)).await;

    rig.clock.wait_sleep(SBP_POLL_MS).await;
    rig.clock.advance(SBP_POLL_MS);
    let order: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| o.order.is_some())
        .await;
    assert_eq!(order.order.unwrap().order_id, "ord-s1");
    assert_eq!(rig.pay_server.count("/api/binds/start"), 1);
    assert_eq!(rig.pay_server.count("/api/checkout"), 1);
}
