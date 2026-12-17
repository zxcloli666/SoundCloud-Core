use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::common::fixtures::{
    binds_payload, order_payload, shared_none_payload, subscription_payload,
};
use crate::common::{Rig, ScriptedFetch, sign_bundle_v3};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, ORDER_KEY, PayChooserView, PayOrderActionView, PayOrderPhase, PayOrderView,
    PayStep, PayTrialMode,
};
use sc_pay_card::Response;
use serde_json::{Value, json};

const ORDER_LUA: &str = r#"
local p = inputs.params or {}
if inputs.action == "refresh" then
  local r = http({ url = "https://cispay.app/init?regen=1", method = "POST" })
  local b = json_decode(r.body)
  return { state = "qr", qr = b.qr, url = p.payment_url, expires_in = 600, can_refresh = true, poll_ms = 3000 }
end
if inputs.action == "poll" then
  local r = http({ url = "https://cispay.app/status", method = "GET" })
  local b = json_decode(r.body)
  if b.status == "PAID" then return { state = "succeeded" } end
  return { state = "pending", poll_ms = 3000 }
end
local r = http({ url = "https://cispay.app/init", method = "POST" })
if r.status ~= 200 then
  return { state = "open", url = p.payment_url }
end
local b = json_decode(r.body)
return { state = "qr", qr = b.qr, url = p.payment_url, expires_in = 900, can_refresh = true, poll_ms = 3000 }
"#;

fn cispay_plans_payload(renew_offers: bool) -> Value {
    json!({
        "api": 2,
        "plans": [
            { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 299, "USD": 499, "XTR": 199 } },
            { "id": "m12", "months": 12, "period_days": 365, "savings_pct": 33, "price": { "RUB": 2390, "USD": 3990, "XTR": 1590 } }
        ],
        "shared": [
            { "tier": "duo", "seats": 1, "plans": [
                { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 449, "USD": 749, "XTR": 299 } }
            ]}
        ],
        "methods": [
            { "id": "sbp", "tag": "ru", "currency": "RUB", "flow": "open", "bind": null, "renew_plans": ["m1"], "renew_offers": renew_offers, "period_days": 30, "gift": true, "shared": true },
            { "id": "card_ru", "tag": "ru", "currency": "RUB", "flow": "charge", "bind": { "flow": "card_form", "currency": "RUB" }, "renew_plans": ["m1"], "renew_offers": true, "period_days": 30, "gift": true, "shared": true }
        ]
    })
}

fn cispay_trial_payload() -> Value {
    json!({
        "available": true,
        "days": 7,
        "methods": ["sbp", "card_ru"],
        "method_terms": [
            { "method": "sbp", "mode": "checkout", "days": 7, "initial_amount_minor": 1, "currency": "RUB" },
            { "method": "card_ru", "mode": "bind", "days": 3, "initial_amount_minor": 0, "currency": "RUB" }
        ],
        "reason": null,
        "active": null
    })
}

#[tokio::test]
async fn script_order_shows_qr_refreshes_in_place_and_grants_on_paid() {
    let paid = Arc::new(AtomicBool::new(false));
    let paid_api = paid.clone();
    let paid_fetch = paid.clone();
    let checkouts = Arc::new(AtomicUsize::new(0));
    let checkouts_h = checkouts.clone();

    let bundle = sign_bundle_v3(
        "cispay_sbp",
        &["cispay.app"],
        &["cispay.app"],
        &["sub.nspk.ru", "qr.nspk.ru"],
        ORDER_LUA,
    );
    let action = json!({
        "type": "run",
        "bundle": bundle,
        "params": {
            "tx_id": "tx-1",
            "payment_url": "https://cispay.app/pay/tx-1",
            "is_subscription": true
        }
    });
    let action_checkout = action.clone();
    let action_poll = action.clone();

    let fetch = ScriptedFetch::new(move |req| {
        if req.url.ends_with("/init") {
            Response {
                status: 200,
                body: br#"{"qr":"https://sub.nspk.ru/qr-first"}"#.to_vec(),
                error: None,
            }
        } else if req.url.ends_with("/init?regen=1") {
            Response {
                status: 200,
                body: br#"{"qr":"https://sub.nspk.ru/qr-second"}"#.to_vec(),
                error: None,
            }
        } else {
            let status = if paid_fetch.load(Ordering::SeqCst) {
                "PAID"
            } else {
                "PENDING"
            };
            Response {
                status: 200,
                body: format!(r#"{{"status":"{status}"}}"#).into_bytes(),
                error: None,
            }
        }
    });

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &cispay_plans_payload(true).to_string()),
                "/api/me/subscription" => {
                    let prem = paid_api.load(Ordering::SeqCst);
                    Reply::json(
                        200,
                        &subscription_payload(prem, Value::Null, cispay_trial_payload())
                            .to_string(),
                    )
                }
                "/api/binds" => {
                    let mut body = binds_payload("none", "none");
                    body["trial"] = cispay_trial_payload();
                    Reply::json(200, &body.to_string())
                }
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/checkout" => {
                    checkouts_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &order_payload(
                            "ord-script-1",
                            "pending",
                            "sbp",
                            action_checkout.clone(),
                            None,
                        )
                        .to_string(),
                    )
                }
                "/api/orders/ord-script-1" => {
                    if paid_api.load(Ordering::SeqCst) {
                        Reply::json(
                            200,
                            &order_payload("ord-script-1", "granted", "sbp", Value::Null, None)
                                .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-script-1",
                                "pending",
                                "sbp",
                                action_poll.clone(),
                                None,
                            )
                            .to_string(),
                        )
                    }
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

    // Trial terms reflect Cispay 7d / 1 RUB vs Boosty 3d / 0 RUB.
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.trial_days, 7);
    assert_eq!(chooser.trial_initial_minor, 1);
    assert_eq!(chooser.trial_mode, Some(PayTrialMode::Checkout));
    assert_eq!(chooser.trial_zero_text, "1 ₽");

    rig.call("pay.pick_trial_method", json!({ "method_id": "card_ru" }))
        .await;
    let chooser_card: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser_card.trial_days, 3);
    assert_eq!(chooser_card.trial_initial_minor, 0);
    assert_eq!(chooser_card.trial_mode, Some(PayTrialMode::Bind));

    // Duo allows push-recurring SBP.
    rig.call("pay.set_tier", json!({ "tier": "duo" })).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    let duo_chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(duo_chooser.renew_available);

    // Start checkout trial via SBP -> runs v3 Lua bundle -> displays QR.
    rig.call("pay.trial_checkout", json!({ "method_id": "sbp" }))
        .await;
    let view: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            matches!(v.action, Some(PayOrderActionView::Qr { .. }))
        })
        .await;
    assert_eq!(view.phase, PayOrderPhase::Waiting);
    match &view.action {
        Some(PayOrderActionView::Qr {
            payload,
            matrix,
            url,
            can_refresh,
            expires_at,
        }) => {
            assert_eq!(payload, "https://sub.nspk.ru/qr-first");
            assert!(matrix.as_ref().is_some_and(|m| m.size >= 21));
            assert_eq!(url.as_deref(), Some("https://cispay.app/pay/tx-1"));
            assert!(*can_refresh);
            assert!(expires_at.is_some());
        }
        other => panic!("expected qr, got {other:?}"),
    }

    // Manual refresh rotates QR in-place without creating another order.
    rig.call("pay.order_refresh_qr", json!(null)).await;
    let refreshed: PayOrderView = rig.slice(ORDER_KEY);
    match &refreshed.action {
        Some(PayOrderActionView::Qr { payload, .. }) => {
            assert_eq!(payload, "https://sub.nspk.ru/qr-second");
        }
        other => panic!("expected refreshed qr, got {other:?}"),
    }
    assert_eq!(checkouts.load(Ordering::SeqCst), 1);

    // Mark PAID, advance clock so script poll hits PAID and triggers server grant.
    paid.store(true, Ordering::SeqCst);
    rig.clock.advance(3_000);
    rig.wait_slice(CHOOSER_KEY, |c: &PayChooserView| c.step == PayStep::Success)
        .await;
}
