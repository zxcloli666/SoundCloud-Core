use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::fixtures::{
    confirm_bundle, not_found, order_payload, standard, subscription_payload, trial_available,
};
use common::{Rig, route};
use sc_api::testing::{Gate, Reply};
use sc_pay::testing::FakeWindowAction;
use sc_pay::{
    ORDER_KEY, ORDER_POLL_MS, PayConfirmState, PayOrderActionView, PayOrderView,
    PaySubscriptionView, SUBSCRIPTION_KEY,
};
use serde_json::{Value, json};

fn confirm_handler(hit: &sc_api::testing::Hit) -> Reply {
    let path = route(hit);
    let bundle = confirm_bundle();
    standard(path).unwrap_or_else(|| match path {
        "/api/checkout" | "/api/orders/ord-c1" => Reply::json(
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
}

async fn open_confirm_window(rig: &Rig) {
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;
    rig.window.wait_open().await;
    rig.wait_slice(ORDER_KEY, |o: &PayOrderView| {
        matches!(
            o.action,
            Some(PayOrderActionView::Confirm {
                state: PayConfirmState::Open
            })
        )
    })
    .await;
}

#[tokio::test]
async fn account_switch_during_a_request_keeps_the_new_account_clean() {
    let gate = Gate::closed();
    let held = gate.clone();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            match path {
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(true, Value::Null, trial_available()).to_string(),
                )
                .until(&held),
                _ => standard(path).unwrap_or_else(not_found),
            }
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;

    let refresh = rig.call("pay.refresh_subscription", json!(null));
    let switch = async {
        rig.call("auth.logout", json!(null)).await;
        rig.wait_slice(SUBSCRIPTION_KEY, |v: &PaySubscriptionView| !v.loading)
            .await;
        gate.open();
        gate.open();
    };
    tokio::join!(refresh, switch);

    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(!sub.premium);
    assert!(!sub.loaded);
}

#[tokio::test]
async fn cancel_closes_the_confirm_window() {
    let rig = Rig::start(
        confirm_handler,
        vec![FakeWindowAction::HoldUntilClosed],
        None,
    )
    .await;
    open_confirm_window(&rig).await;
    let before = rig.window.close_count();

    rig.call("pay.checkout_cancel", json!(null)).await;
    tokio::time::timeout(Duration::from_secs(5), rig.window.wait_closes(before + 1))
        .await
        .unwrap();
}

#[tokio::test]
async fn dropping_the_app_closes_the_window_and_ends_the_tasks() {
    let rig = Rig::start(
        confirm_handler,
        vec![FakeWindowAction::HoldUntilClosed],
        None,
    )
    .await;
    open_confirm_window(&rig).await;

    let before = rig.window.close_count();
    let Rig {
        app,
        auth,
        pay,
        window,
        clock,
        pay_server,
        ..
    } = rig;
    drop(pay);
    drop(auth);
    drop(app);
    tokio::time::timeout(Duration::from_secs(5), window.wait_closes(before + 1))
        .await
        .unwrap();
    clock.advance(ORDER_POLL_MS);
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(pay_server.count("/api/orders/ord-c1"), 0);
}

#[tokio::test]
async fn external_subscription_mismatch_triggers_fresh_auth_check() {
    let pay_premium = Arc::new(AtomicBool::new(false));
    let pay_flag = pay_premium.clone();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            match path {
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(
                        pay_flag.load(Ordering::SeqCst),
                        Value::Null,
                        trial_available(),
                    )
                    .to_string(),
                ),
                _ => standard(path).unwrap_or_else(not_found),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while rig.catalog_server.count("/me/subscription") < 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let boot_paths: Vec<String> = rig
        .catalog_server
        .hits()
        .into_iter()
        .filter(|h| h.path.starts_with("/me/subscription"))
        .map(|h| h.path)
        .collect();
    assert_eq!(boot_paths, ["/me/subscription"]);

    pay_premium.store(true, Ordering::SeqCst);
    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.call("pay.refresh_subscription", json!(null)).await;
    rig.wait_auth_premium(true).await;

    let sub_paths: Vec<String> = rig
        .catalog_server
        .hits()
        .into_iter()
        .filter(|h| h.path.starts_with("/me/subscription"))
        .map(|h| h.path)
        .collect();
    assert_eq!(
        sub_paths,
        ["/me/subscription", "/me/subscription?refresh=1"]
    );
}
