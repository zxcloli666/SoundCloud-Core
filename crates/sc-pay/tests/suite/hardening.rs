use crate::common;

use common::fixtures::{confirm_bundle, not_found, open_order, order_payload, standard};
use common::{Rig, route};
use sc_api::testing::Reply;
use sc_pay::testing::FakeWindowAction;
use sc_pay::{ORDER_KEY, PayConfirmState, PayOrderActionView, PayOrderPhase, PayOrderView};
use serde_json::json;

async fn checkout_crypto(rig: &Rig) {
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    rig.call("pay.checkout", json!(null)).await;
}

#[tokio::test]
async fn unsafe_main_url_is_not_opened_and_the_order_keeps_waiting() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => Reply::json(
                    200,
                    &open_order("ord-1", "file:///etc/passwd", json!([])).to_string(),
                ),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    checkout_crypto(&rig).await;

    assert!(rig.opener.urls().is_empty());
    let order: PayOrderView = rig.slice(ORDER_KEY);
    assert_eq!(order.phase, PayOrderPhase::Waiting);
    assert_eq!(
        order.action,
        Some(PayOrderActionView::Wait { charging: false })
    );
}

#[tokio::test]
async fn unsafe_alt_links_are_dropped_and_manual_opens_are_checked() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => Reply::json(
                    200,
                    &open_order(
                        "ord-1",
                        "https://t.me/CryptoBot?start=1",
                        json!([
                            { "kind": "mini", "url": "http://127.0.0.1/steal" },
                            { "kind": "mini", "url": "javascript:alert(1)" },
                            { "kind": "mini", "url": "https://t.me/CryptoBot/app?start=1" }
                        ]),
                    )
                    .to_string(),
                ),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    checkout_crypto(&rig).await;

    assert_eq!(rig.opener.urls(), vec!["https://t.me/CryptoBot?start=1"]);
    let order: PayOrderView = rig.slice(ORDER_KEY);
    let Some(PayOrderActionView::Open { alt, .. }) = order.action else {
        panic!("expected an open action");
    };
    assert_eq!(alt.len(), 1);

    for bad in [
        "http://t.me/x",
        "https://user:pw@t.me/x",
        "https://localhost/x",
        "file:///etc/passwd",
    ] {
        let _ = rig
            .app
            .dispatch("pay.open_checkout_url", json!({ "url": bad }))
            .await;
    }
    assert_eq!(rig.opener.urls().len(), 1);
    rig.call(
        "pay.open_checkout_url",
        json!({ "url": "https://t.me/CryptoBot/app?start=1" }),
    )
    .await;
    assert_eq!(rig.opener.urls().len(), 2);
}

#[tokio::test]
async fn page_judge_allows_only_blank_and_acceptable_pages() {
    let bundle = confirm_bundle();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/checkout" => Reply::json(
                    200,
                    &order_payload(
                        "ord-c1",
                        "pending",
                        "card_ru",
                        json!({ "type": "confirm", "url": "https://acq.test/3ds", "bundle": bundle }),
                        None,
                    )
                    .to_string(),
                ),
                _ => not_found(),
            })
        },
        vec![FakeWindowAction::Probe(vec![
            "about:blank".to_string(),
            "about:srcdoc".to_string(),
            "http://acq.test/x".to_string(),
            "https://user:pw@acq.test/x".to_string(),
            "file:///etc/passwd".to_string(),
            "https://acq.test/ok".to_string(),
        ])],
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
    rig.wait_slice(ORDER_KEY, |o: &PayOrderView| {
        matches!(
            o.action,
            Some(PayOrderActionView::Confirm {
                state: PayConfirmState::Closed
            })
        )
    })
    .await;

    let verdicts: Vec<bool> = rig.window.probed().into_iter().map(|(_, v)| v).collect();
    assert_eq!(verdicts, vec![true, false, false, false, false, true]);
}
