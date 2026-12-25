use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, order_payload, page_card_bundle, plans_payload, shared_none_payload,
    subscription_payload, trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::{Hit, Reply};
use sc_pay::{
    CARD_LINK_KEY, CHOOSER_KEY, ORDER_KEY, PayCardLinkPhase, PayCardLinkView, PayChooserView,
    PayOrderPhase, PayOrderView, PaySbpLinkPhase, PaySbpLinkView, PayStep, SBP_LINK_KEY,
};
use serde_json::{Value, json};

fn base_reply(hit: &Hit, premium: bool) -> Reply {
    let path = hit.path.split('?').next().unwrap_or("");
    match path {
        "/api/plans" => Reply::json(200, &plans_payload().to_string()),
        "/api/me/subscription" => Reply::json(
            200,
            &subscription_payload(premium, Value::Null, trial_available()).to_string(),
        ),
        "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
        "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
        _ => Reply::json(200, "{}"),
    }
}

fn bind_start_reply(body: &str, bundle: &sc_pay_card::Bundle, id: i64) -> Reply {
    if body.contains("\"sbp\"") {
        Reply::json(
            200,
            &json!({
                "api": 2,
                "state": "open",
                "session_id": id,
                "method": "sbp",
                "flow": "qr",
                "expires_at": START_SECS + 300,
                "qr": { "uri": format!("https://qr.nspk.ru/link-{id}"), "png": "" }
            })
            .to_string(),
        )
    } else {
        Reply::json(
            200,
            &json!({
                "api": 2,
                "state": "open",
                "session_id": id,
                "method": "card_ru",
                "flow": "card_form",
                "expires_at": START_SECS + 600,
                "runner": { "bundle": bundle, "params": { "sid": format!("s{id}") } }
            })
            .to_string(),
        )
    }
}

#[tokio::test]
async fn chooser_back_navigation_premium_and_link_buying_flags() {
    let premium = Arc::new(AtomicBool::new(false));
    let prem_h = premium.clone();
    let bundle = page_card_bundle();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/binds/start" => bind_start_reply(&hit.body, &bundle, 61),
                "/api/binds/cancel" => Reply::json(200, &binds_payload("none", "none").to_string()),
                _ => base_reply(hit, prem_h.load(Ordering::SeqCst)),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    for step in ["overview", "method"] {
        rig.call("pay.set_step", json!({ "step": step })).await;
        assert_eq!(rig.slice::<PayChooserView>(CHOOSER_KEY).back_step, None);
    }
    for step in ["redeem", "invite", "gifts", "plan"] {
        rig.call("pay.set_step", json!({ "step": step })).await;
        assert_eq!(
            rig.slice::<PayChooserView>(CHOOSER_KEY).back_step,
            Some(PayStep::Overview)
        );
    }

    premium.store(true, Ordering::SeqCst);
    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.call("pay.refresh_subscription", json!(null)).await;

    for step in ["overview", "method", "redeem", "invite", "gifts", "plan"] {
        rig.call("pay.set_step", json!({ "step": step })).await;
        assert_eq!(
            rig.slice::<PayChooserView>(CHOOSER_KEY).back_step,
            Some(PayStep::Manage)
        );
    }

    for (rpc, method) in [
        ("pay.card_link_start", "card_ru"),
        ("pay.sbp_link_start", "sbp"),
    ] {
        for (trial, for_checkout, want_back, want_buying) in [
            (false, true, PayStep::Method, true),
            (true, false, PayStep::Trial, true),
            (false, false, PayStep::Manage, false),
        ] {
            rig.call(
                rpc,
                json!({ "method": method, "trial": trial, "for_checkout": for_checkout }),
            )
            .await;
            let c: PayChooserView = rig.slice(CHOOSER_KEY);
            assert_eq!(c.back_step, Some(want_back));
            assert_eq!(c.buying, want_buying);
            rig.call("pay.back", json!(null)).await;
        }
    }
}

#[tokio::test]
async fn pay_back_cancels_card_sbp_and_order_and_relink_refreshes_binds() {
    let bundle = page_card_bundle();
    let cancel_hits = Arc::new(AtomicUsize::new(0));
    let cancel_h = cancel_hits.clone();
    let binds_hits = Arc::new(AtomicUsize::new(0));
    let binds_h = binds_hits.clone();
    let checkout_mode = Arc::new(AtomicUsize::new(0));
    let mode_h = checkout_mode.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/binds" => {
                    binds_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(200, &binds_payload("linked", "none").to_string())
                }
                "/api/binds/start" => bind_start_reply(&hit.body, &bundle, 71),
                "/api/binds/cancel" => {
                    cancel_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(200, &binds_payload("linked", "none").to_string())
                }
                "/api/checkout" => {
                    if mode_h.load(Ordering::SeqCst) == 0 {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-back-1",
                                "pending",
                                "sbp",
                                json!({ "type": "qr", "qr": "https://qr.nspk.ru/ord-back-1" }),
                                None,
                            )
                            .to_string(),
                        )
                    } else {
                        Reply::json(
                            200,
                            &order_payload(
                                "ord-relink-2",
                                "failed",
                                "card_ru",
                                Value::Null,
                                Some("relink"),
                            )
                            .to_string(),
                        )
                    }
                }
                _ => base_reply(hit, false),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_ru", "trial": false, "for_checkout": true }),
    )
    .await;
    rig.call("pay.back", json!(null)).await;
    assert_eq!(cancel_hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.slice::<PayCardLinkView>(CARD_LINK_KEY).phase,
        PayCardLinkPhase::Idle
    );

    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": true, "for_checkout": false }),
    )
    .await;
    rig.call("pay.back", json!(null)).await;
    assert_eq!(cancel_hits.load(Ordering::SeqCst), 2);
    assert_eq!(
        rig.slice::<PaySbpLinkView>(SBP_LINK_KEY).phase,
        PaySbpLinkPhase::Idle
    );

    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call("pay.pick_method", json!({ "method_id": "sbp" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": false })).await;
    rig.call("pay.checkout", json!(null)).await;
    assert_eq!(
        rig.slice::<PayOrderView>(ORDER_KEY).phase,
        PayOrderPhase::Waiting
    );
    rig.call("pay.back", json!(null)).await;
    assert_eq!(
        rig.slice::<PayOrderView>(ORDER_KEY).phase,
        PayOrderPhase::Idle
    );
    assert_eq!(
        rig.slice::<PayChooserView>(CHOOSER_KEY).step,
        PayStep::Method
    );

    checkout_mode.store(1, Ordering::SeqCst);
    rig.call("pay.pick_method", json!({ "method_id": "card_ru" }))
        .await;
    rig.call("pay.set_renew", json!({ "renew": true })).await;
    rig.call("pay.checkout", json!(null)).await;
    assert!(rig.slice::<PayOrderView>(ORDER_KEY).relink);
    let before_binds = binds_hits.load(Ordering::SeqCst);
    rig.call("pay.checkout_cancel", json!(null)).await;
    assert_eq!(binds_hits.load(Ordering::SeqCst), before_binds + 1);
}
