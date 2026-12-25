use crate::common;

use common::fixtures::{
    confirm_bundle, not_found, open_order, order_payload, plans_payload, standard,
    subscription_payload, trial_available,
};
use common::{Rig, route};
use sc_api::testing::Reply;
use sc_pay::testing::FakeWindowAction;
use sc_pay::{
    CHOOSER_KEY, OFFER_KEY, ORDER_KEY, ORDER_POLL_MS, PLANS_KEY, PayChooserView, PayMethodId,
    PayOfferSlice, PayOrderActionView, PayOrderFailure, PayOrderPhase, PayOrderStatus,
    PayOrderView, PayPlansView, PaySubscriptionView, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

async fn checkout_crypto(rig: &Rig) {
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    rig.call("pay.checkout", json!(null)).await;
}

#[tokio::test]
async fn unknown_server_values_do_not_fail_the_response() {
    let mut plans = plans_payload();
    plans["methods"].as_array_mut().unwrap().push(json!({
        "id": "hologram", "tag": "world", "currency": "USD", "flow": "open",
        "renew_plans": [], "period_days": null, "gift": true, "shared": false, "bind": null
    }));
    let mut quad = plans["shared"][0].clone();
    quad["tier"] = json!("quad");
    plans["shared"].as_array_mut().unwrap().push(quad);
    let mut sub = subscription_payload(true, Value::Null, trial_available());
    sub["sources"][0]["category"] = json!("mystery");

    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            match path {
                "/api/plans" => Reply::json(200, &plans.to_string()),
                "/api/me/subscription" => Reply::json(200, &sub.to_string()),
                "/api/checkout" => {
                    let mut order =
                        open_order("ord-1", "https://t.me/CryptoBot?start=1", json!([]));
                    order["status"] = json!("mystery");
                    Reply::json(200, &order.to_string())
                }
                _ => standard(path).unwrap_or_else(not_found),
            }
        },
        vec![],
        None,
    )
    .await;
    checkout_crypto(&rig).await;

    let plans: PayPlansView = rig.slice(PLANS_KEY);
    assert!(plans.loaded);
    assert_eq!(plans.plans.len(), 3);
    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(sub.loaded && sub.premium);
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert!(
        chooser
            .methods
            .iter()
            .any(|m| m.id == PayMethodId::CryptoTg)
    );
    let order: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(order.phase, PayOrderPhase::Waiting);
    assert_eq!(order.order.unwrap().status, PayOrderStatus::Unknown);
}

#[tokio::test]
async fn closed_confirm_page_reports_confirm_closed() {
    let bundle = confirm_bundle();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            let confirm = |status: &str, reason: Option<&str>| {
                Reply::json(
                    200,
                    &order_payload(
                        "ord-c1",
                        status,
                        "card_ru",
                        json!({ "type": "confirm", "url": "https://acq.test/3ds", "bundle": bundle }),
                        reason,
                    )
                    .to_string(),
                )
            };
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => confirm("pending", None),
                "/api/orders/ord-c1" => confirm("expired", Some("confirm_closed")),
                _ => not_found(),
            })
        },
        vec![FakeWindowAction::Close],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    let failed: PayOrderView = rig
        .wait_slice(ORDER_KEY, |o: &PayOrderView| {
            o.phase == PayOrderPhase::Failed
        })
        .await;
    assert_eq!(failed.failure, Some(PayOrderFailure::ConfirmClosed));
}

#[tokio::test]
async fn alt_links_survive_a_poll_that_omits_them() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => Reply::json(
                    200,
                    &open_order(
                        "ord-1",
                        "https://t.me/CryptoBot?start=1",
                        json!([{ "kind": "mini", "url": "https://t.me/CryptoBot/app?start=1" }]),
                    )
                    .to_string(),
                ),
                "/api/orders/ord-1" => Reply::json(
                    200,
                    &open_order("ord-1", "https://t.me/CryptoBot?start=1", json!([])).to_string(),
                ),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    checkout_crypto(&rig).await;

    rig.clock.wait_sleep(ORDER_POLL_MS).await;
    rig.clock.advance(ORDER_POLL_MS);
    rig.clock.wait_sleep(ORDER_POLL_MS).await;

    let order: PayOrderView = rig.slice(ORDER_KEY);
    let Some(PayOrderActionView::Open { alt, .. }) = order.action else {
        panic!("expected an open action");
    };
    assert_eq!(alt.len(), 1);
    rig.call(
        "pay.open_checkout_url",
        json!({ "url": "https://t.me/CryptoBot/app?start=1" }),
    )
    .await;
    assert_eq!(rig.opener.urls().len(), 2);
}

#[tokio::test]
async fn stars_are_hidden_while_an_offer_is_active() {
    let rig = Rig::start(
        |hit| match route(hit) {
            "/api/me/offer" => Reply::json(
                200,
                r#"{"api":2,"offer":{"id":"off1","plan_id":"m1","price":{"RUB":99,"USD":149},"list_price":null,"currency":"RUB","requires_bind":false,"grant_days":30,"renews_at_price":null,"ends_at":1800100000,"proof":{"plays":0,"days":0}}}"#,
            ),
            other => standard(other).unwrap_or_else(not_found),
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.call("pay.open", json!({})).await;
    let plain: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(plain.offer_id, None);
    assert!(plain.methods.iter().any(|m| m.id == PayMethodId::Stars));

    rig.call("pay.open", json!({ "offer_id": "off1" })).await;
    let offered: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(offered.offer_id.as_deref(), Some("off1"));
    assert!(!offered.methods.is_empty());
    assert!(offered.methods.iter().all(|m| m.id != PayMethodId::Stars));
}
