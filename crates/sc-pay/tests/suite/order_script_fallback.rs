use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::common::fixtures::{
    binds_payload, order_payload, shared_none_payload, subscription_payload,
};
use crate::common::{Rig, ScriptedFetch, sign_bundle_v3};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, ORDER_KEY, PayChooserView, PayOrderActionView, PayOrderPhase, PayOrderView,
    PayStep,
};
use sc_pay_card::Response;
use serde_json::{Value, json};

const FAILING_ORDER_LUA: &str = r#"
local r = http({ url = "https://cispay.app/init", method = "POST" })
if r.status ~= 200 then
  return { state = "failed", reason = "init_sbp_" .. tostring(r.status) }
end
local b = json_decode(r.body)
return { state = "qr", qr = b.qr, url = inputs.params.payment_url, expires_in = 900 }
"#;

fn sbp_plans() -> Value {
    json!({
        "api": 2,
        "plans": [
            { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 299, "USD": 499, "XTR": 199 } }
        ],
        "shared": [],
        "methods": [
            { "id": "sbp", "tag": "ru", "currency": "RUB", "flow": "open", "bind": null, "renew_plans": ["m1"], "renew_offers": false, "period_days": 30, "gift": true, "shared": false },
            { "id": "card_ru", "tag": "ru", "currency": "RUB", "flow": "open", "bind": null, "renew_plans": [], "renew_offers": false, "period_days": 30, "gift": true, "shared": false }
        ]
    })
}

fn with_ladder(mut v: Value, step: &str, fallback_available: bool) -> Value {
    v["step"] = json!(step);
    v["fallback_available"] = json!(fallback_available);
    v
}

#[tokio::test]
async fn sbp_once_full_four_step_ladder_auto_and_manual_fallback() {
    let paid_final = Arc::new(AtomicBool::new(false));
    let paid_h = paid_final.clone();
    let seen_tried: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_h = seen_tried.clone();

    let bundle = sign_bundle_v3(
        "cispay_sbp",
        &["cispay.app"],
        &["cispay.app"],
        &["sub.nspk.ru", "qr.nspk.ru"],
        FAILING_ORDER_LUA,
    );
    let run_action = json!({
        "type": "run",
        "bundle": bundle,
        "params": {
            "tx_id": "tx-1",
            "payment_url": "https://cispay.app/pay/tx-1",
            "is_subscription": false
        }
    });
    let fetch = ScriptedFetch::new(|_| Response {
        status: 500,
        body: b"{}".to_vec(),
        error: None,
    });

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &sbp_plans().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(paid_h.load(Ordering::SeqCst), Value::Null, Value::Null)
                        .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => Reply::json(
                    200,
                    &with_ladder(
                        order_payload("ord-cispay-1", "pending", "sbp", run_action.clone(), None),
                        "cispay:script",
                        true,
                    )
                    .to_string(),
                ),
                "/api/orders/ord-cispay-1/fallback" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    let tried: Vec<String> = serde_json::from_value(body["tried"].clone()).unwrap();
                    seen_h.lock().unwrap().push(tried);
                    Reply::json(
                        200,
                        &with_ladder(
                            order_payload(
                                "ord-platega-qr",
                                "pending",
                                "sbp",
                                json!({ "type": "qr", "qr": "https://qr.nspk.ru/platega", "url": null }),
                                None,
                            ),
                            "platega:qr",
                            true,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-platega-qr/fallback" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    let tried: Vec<String> = serde_json::from_value(body["tried"].clone()).unwrap();
                    seen_h.lock().unwrap().push(tried);
                    Reply::json(
                        200,
                        &with_ladder(
                            order_payload(
                                "ord-cispay-open",
                                "pending",
                                "sbp",
                                json!({ "type": "open", "url": "https://cispay.app/pay/tx-1", "alt": [] }),
                                None,
                            ),
                            "cispay:open",
                            true,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-cispay-open/fallback" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    let tried: Vec<String> = serde_json::from_value(body["tried"].clone()).unwrap();
                    seen_h.lock().unwrap().push(tried);
                    Reply::json(
                        200,
                        &with_ladder(
                            order_payload(
                                "ord-platega-open",
                                "pending",
                                "sbp",
                                json!({ "type": "open", "url": "https://pay.platega.io/hosted-4", "alt": [] }),
                                None,
                            ),
                            "platega:open",
                            false,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-platega-open" => {
                    let st = if paid_h.load(Ordering::SeqCst) {
                        "granted"
                    } else {
                        "pending"
                    };
                    Reply::json(
                        200,
                        &with_ladder(
                            order_payload("ord-platega-open", st, "sbp", Value::Null, None),
                            "platega:open",
                            false,
                        )
                        .to_string(),
                    )
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        Some(fetch),
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;

    let step2: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            v.order.as_ref().map(|o| o.order_id.as_str()) == Some("ord-platega-qr")
        })
        .await;
    assert_eq!(step2.phase, PayOrderPhase::Waiting);
    assert!(step2.fallback_available);
    assert!(rig.opener.urls().is_empty());
    match &step2.action {
        Some(PayOrderActionView::Qr { payload, url, .. }) => {
            assert_eq!(payload, "https://qr.nspk.ru/platega");
            assert_eq!(*url, None);
        }
        other => panic!("expected platega qr, got {other:?}"),
    }

    rig.call("pay.fallback", json!(null)).await;
    let step3: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(
        step3.order.as_ref().map(|o| o.order_id.as_str()),
        Some("ord-cispay-open")
    );
    assert!(step3.fallback_available);
    assert_eq!(rig.opener.urls(), vec!["https://cispay.app/pay/tx-1"]);

    rig.call("pay.fallback", json!(null)).await;
    let step4: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(
        step4.order.as_ref().map(|o| o.order_id.as_str()),
        Some("ord-platega-open")
    );
    assert!(!step4.fallback_available);
    assert_eq!(
        rig.opener.urls(),
        vec![
            "https://cispay.app/pay/tx-1",
            "https://pay.platega.io/hosted-4"
        ]
    );

    let recorded = seen_tried.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![
            vec!["cispay:script".to_string()],
            vec!["cispay:script".to_string(), "platega:qr".to_string()],
            vec![
                "cispay:script".to_string(),
                "platega:qr".to_string(),
                "cispay:open".to_string()
            ],
        ]
    );

    paid_final.store(true, Ordering::SeqCst);
    rig.clock.wait_sleep(2_500).await;
    rig.clock.advance(2_500);
    rig.wait_slice(CHOOSER_KEY, |c: &PayChooserView| c.step == PayStep::Success)
        .await;
}

#[tokio::test]
async fn script_failure_with_503_fallback_opens_saved_cispay_url_and_card_ru_hides_fallback() {
    let paid = Arc::new(AtomicBool::new(false));
    let paid_h = paid.clone();
    let fallback_hits = Arc::new(AtomicUsize::new(0));
    let fb_h = fallback_hits.clone();

    let bundle = sign_bundle_v3(
        "cispay_sbp",
        &["cispay.app"],
        &["cispay.app"],
        &["sub.nspk.ru", "qr.nspk.ru"],
        FAILING_ORDER_LUA,
    );
    let run_action = json!({
        "type": "run",
        "bundle": bundle,
        "params": {
            "tx_id": "tx-rec",
            "payment_url": "https://cispay.app/pay/tx-rec",
            "is_subscription": true
        }
    });
    let fetch = ScriptedFetch::new(|_| Response {
        status: 503,
        body: b"{}".to_vec(),
        error: None,
    });

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &sbp_plans().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(paid_h.load(Ordering::SeqCst), Value::Null, Value::Null)
                        .to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    if body["method"] == "card_ru" {
                        Reply::json(
                            200,
                            &with_ladder(
                                order_payload(
                                    "ord-card-1",
                                    "pending",
                                    "card_ru",
                                    json!({ "type": "open", "url": "https://pay.platega.io/card", "alt": [] }),
                                    None,
                                ),
                                "platega:open",
                                false,
                            )
                            .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &with_ladder(
                                order_payload("ord-rec-1", "pending", "sbp", run_action.clone(), None),
                                "cispay:script",
                                true,
                            )
                            .to_string(),
                        )
                    }
                }
                "/api/orders/ord-rec-1/fallback" | "/api/orders/ord-card-1/fallback" => {
                    fb_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(503, r#"{"message":"no_fallback"}"#)
                }
                "/api/orders/ord-rec-1" => {
                    let st = if paid_h.load(Ordering::SeqCst) {
                        "granted"
                    } else {
                        "pending"
                    };
                    Reply::json(
                        200,
                        &with_ladder(
                            order_payload("ord-rec-1", st, "sbp", run_action.clone(), None),
                            "cispay:script",
                            true,
                        )
                        .to_string(),
                    )
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        Some(fetch),
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    rig.call("pay.checkout", json!(null)).await;

    let card_view: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            v.order.as_ref().map(|o| o.order_id.as_str()) == Some("ord-card-1")
        })
        .await;
    assert!(!card_view.fallback_available);
    rig.call("pay.fallback", json!(null)).await;
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 0);

    rig.call("pay.checkout_cancel", json!(null)).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": true })).await;
    rig.call("pay.checkout", json!(null)).await;

    let open_view: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            matches!(v.action, Some(PayOrderActionView::Open { .. }))
        })
        .await;
    assert!(!open_view.fallback_available);
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 1);
    assert!(
        rig.opener
            .urls()
            .contains(&"https://cispay.app/pay/tx-rec".to_string())
    );

    paid.store(true, Ordering::SeqCst);
    rig.clock.wait_sleep(2_500).await;
    rig.clock.advance(2_500);
    rig.wait_slice(CHOOSER_KEY, |c: &PayChooserView| c.step == PayStep::Success)
        .await;
}
