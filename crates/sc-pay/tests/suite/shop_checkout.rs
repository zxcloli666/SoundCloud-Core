use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::common::fixtures::{binds_payload, shared_none_payload, subscription_payload};
use crate::common::{Rig, ScriptedFetch, sign_bundle_v3};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, ORDER_KEY, PayChooserView, PayOrderActionView, PayOrderFailure, PayOrderPhase,
    PayOrderView, PayStep, ShopProductKind, TagCaseRewardKind, TagRarity,
};
use sc_pay_card::Response;
use serde_json::{Value, json};

const SHOP_SBP_LUA: &str = r#"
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
local b = json_decode(r.body)
return { state = "qr", qr = b.qr, url = p.payment_url, expires_in = 900, can_refresh = true, poll_ms = 3000 }
"#;

fn shop_order_payload(id: &str, status: &str, action: Value, shop_result: Value) -> Value {
    json!({
        "api": 2,
        "order_id": id,
        "status": status,
        "reason": null,
        "method": "sbp",
        "plan_id": "shop",
        "tier": "solo",
        "amount_minor": 199,
        "currency": "RUB",
        "recurring": false,
        "gift": false,
        "gift_code": null,
        "expires_at": 1_800_000_000,
        "paid_at": null,
        "granted_at": null,
        "premium_until": 0,
        "action": action,
        "product_kind": "tag_case",
        "product_ref": "case-1",
        "shop_result": shop_result
    })
}

fn plans_stub() -> Value {
    json!({
        "api": 2,
        "plans": [
            { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 299, "USD": 499, "XTR": 199 } }
        ],
        "shared": [],
        "methods": [
            { "id": "sbp", "tag": "ru", "currency": "RUB", "flow": "open", "bind": null, "renew_plans": [], "renew_offers": false, "period_days": 30, "gift": true, "shared": true }
        ]
    })
}

#[tokio::test]
async fn shop_checkout_runs_sbp_script_refreshes_qr_and_grants_with_result() {
    let paid = Arc::new(AtomicBool::new(false));
    let paid_api = paid.clone();
    let paid_fetch = paid.clone();
    let shop_posts = Arc::new(AtomicUsize::new(0));
    let shop_posts_h = shop_posts.clone();

    let bundle = sign_bundle_v3(
        "cispay_sbp_shop",
        &["cispay.app"],
        &["cispay.app"],
        &["sub.nspk.ru", "qr.nspk.ru"],
        SHOP_SBP_LUA,
    );
    let action = json!({
        "type": "run",
        "bundle": bundle,
        "params": {
            "tx_id": "shop-tx-1",
            "payment_url": "https://cispay.app/pay/shop-tx-1"
        }
    });
    let action_checkout = action.clone();
    let action_poll = action.clone();

    let fetch = ScriptedFetch::new(move |req| {
        if req.url.ends_with("/init") {
            Response {
                status: 200,
                body: br#"{"qr":"https://qr.nspk.ru/shop-qr-1"}"#.to_vec(),
                error: None,
            }
        } else if req.url.ends_with("/init?regen=1") {
            Response {
                status: 200,
                body: br#"{"qr":"https://qr.nspk.ru/shop-qr-2"}"#.to_vec(),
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
                "/api/plans" => Reply::json(200, &plans_stub().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, Value::Null).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/shop/checkout" => {
                    shop_posts_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &shop_order_payload(
                            "ord-shop-1",
                            "pending",
                            action_checkout.clone(),
                            Value::Null,
                        )
                        .to_string(),
                    )
                }
                "/api/shop/orders/ord-shop-1" => {
                    if paid_api.load(Ordering::SeqCst) {
                        Reply::json(
                            200,
                            &shop_order_payload(
                                "ord-shop-1",
                                "granted",
                                Value::Null,
                                json!({
                                    "kind": "tag_case",
                                    "opening": {
                                        "id": "open-1",
                                        "case_id": "case-1",
                                        "reward_kind": "tag_sku",
                                        "sku_id": "sku-1",
                                        "rolled_rarity": "legendary",
                                        "rolled_label": "cult",
                                        "rolled_style": "mythic_void",
                                        "effective_chance_bps": 200
                                    }
                                }),
                            )
                            .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &shop_order_payload(
                                "ord-shop-1",
                                "pending",
                                action_poll.clone(),
                                Value::Null,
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
    let before_step = rig.slice::<PayChooserView>(CHOOSER_KEY).step;

    rig.call(
        "pay.shop_checkout",
        json!({
            "product_kind": "tag_case",
            "product_ref": "case-1",
            "method": "sbp"
        }),
    )
    .await;

    let view: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            matches!(v.action, Some(PayOrderActionView::Qr { .. }))
        })
        .await;
    assert!(view.shop);
    assert_eq!(view.phase, PayOrderPhase::Waiting);
    assert_eq!(rig.slice::<PayChooserView>(CHOOSER_KEY).step, before_step);
    match &view.action {
        Some(PayOrderActionView::Qr {
            payload,
            matrix,
            can_refresh,
            ..
        }) => {
            assert_eq!(payload, "https://qr.nspk.ru/shop-qr-1");
            assert!(matrix.as_ref().is_some_and(|m| m.size >= 21));
            assert!(*can_refresh);
        }
        other => panic!("expected qr, got {other:?}"),
    }

    rig.call("pay.order_refresh_qr", json!(null)).await;
    let refreshed: PayOrderView = rig.slice(ORDER_KEY);
    match &refreshed.action {
        Some(PayOrderActionView::Qr { payload, .. }) => {
            assert_eq!(payload, "https://qr.nspk.ru/shop-qr-2");
        }
        other => panic!("expected refreshed qr, got {other:?}"),
    }
    assert_eq!(shop_posts.load(Ordering::SeqCst), 1);

    paid.store(true, Ordering::SeqCst);
    rig.clock.advance(3_000);

    let granted: PayOrderView = rig
        .wait_slice(ORDER_KEY, |v: &PayOrderView| {
            v.phase == PayOrderPhase::Granted
        })
        .await;
    assert!(granted.shop);
    assert_eq!(rig.slice::<PayChooserView>(CHOOSER_KEY).step, before_step);
    let summary = granted.order.expect("granted summary");
    assert_eq!(summary.product_kind, Some(ShopProductKind::TagCase));
    assert_eq!(summary.formatted_amount, "199 ₽");
    let opening = summary
        .shop_result
        .expect("shop result")
        .opening
        .expect("case opening");
    assert_eq!(opening.reward_kind, TagCaseRewardKind::TagSku);
    assert_eq!(opening.rolled_rarity, Some(TagRarity::Legendary));
    assert_eq!(opening.rolled_label.as_deref(), Some("cult"));
}

#[tokio::test]
async fn shop_checkout_cancel_stops_polling_and_never_snaps_back() {
    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_stub().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, Value::Null).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/shop/checkout" | "/api/shop/orders/ord-shop-2" => Reply::json(
                    200,
                    &shop_order_payload(
                        "ord-shop-2",
                        "pending",
                        json!({ "type": "qr", "qr": "https://qr.nspk.ru/direct", "url": null }),
                        Value::Null,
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
    rig.call("pay.set_step", json!({ "step": "overview" }))
        .await;

    rig.call(
        "pay.shop_checkout",
        json!({
            "product_kind": "tag_sku",
            "product_ref": "sku-1",
            "method": "sbp"
        }),
    )
    .await;

    let waiting: PayOrderView = rig.slice(ORDER_KEY);
    assert!(waiting.shop);
    assert_eq!(waiting.phase, PayOrderPhase::Waiting);

    rig.call("pay.checkout_cancel", json!(null)).await;
    let canceled: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(canceled.phase, PayOrderPhase::Idle);
    assert!(!canceled.shop);
    assert_eq!(
        rig.slice::<PayChooserView>(CHOOSER_KEY).step,
        PayStep::Overview
    );

    rig.clock.advance(5_000);
    tokio::task::yield_now().await;
    let after: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(after.phase, PayOrderPhase::Idle);
    assert!(!after.shop);
}

#[tokio::test]
async fn shop_checkout_maps_shop_errors_without_touching_chooser() {
    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_stub().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, Value::Null).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/shop/checkout" => {
                    Reply::json(409, r#"{"error":"Conflict","message":"out_of_stock"}"#)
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
    rig.call(
        "pay.shop_checkout",
        json!({
            "product_kind": "tag_sku",
            "product_ref": "sku-sold-out",
            "method": "sbp"
        }),
    )
    .await;

    let failed: PayOrderView = rig.slice(ORDER_KEY);
    assert!(failed.shop);
    assert_eq!(failed.phase, PayOrderPhase::Failed);
    assert_eq!(failed.failure, Some(PayOrderFailure::OutOfStock));
    assert!(rig.slice::<PayChooserView>(CHOOSER_KEY).pay_error.is_none());
}
