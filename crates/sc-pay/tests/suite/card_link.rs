use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, page_card_bundle, plans_payload, shared_none_payload, subscription_payload,
    token_card_bundle, trial_available, trial_grant,
};
use common::{Rig, START_SECS, ScriptedFetch};
use sc_api::testing::Reply;
use sc_pay::testing::FakeWindowAction;
use sc_pay::{
    CARD_LINK_KEY, CARD_POLL_MS, PayCardField, PayCardLinkPhase, PayCardLinkView, PayTrialOutcome,
};
use sc_pay_card::Response;
use serde_json::{Value, json};

#[tokio::test]
async fn card_link_page_flow_with_invalid_card_3ds_and_trial_grant() {
    let step_calls = Arc::new(AtomicUsize::new(0));
    let granted = Arc::new(AtomicBool::new(false));
    let step_h = step_calls.clone();
    let granted_h = granted.clone();
    let bundle = page_card_bundle();

    let fetch = ScriptedFetch::new(|req| {
        assert_eq!(req.url, "https://acq.test/init");
        Response {
            status: 200,
            body: b"{}".to_vec(),
            error: None,
        }
    });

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
                "/api/binds/start" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "state": "open",
                        "session_id": 42,
                        "method": "card_ru",
                        "flow": "card_form",
                        "expires_at": START_SECS + 600,
                        "runner": { "bundle": bundle, "params": { "sid": "s42" } }
                    })
                    .to_string(),
                ),
                "/api/binds/step" => {
                    let n = step_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(200, r#"{"api":2,"state":"pending"}"#)
                    } else {
                        granted_h.store(true, Ordering::SeqCst);
                        Reply::json(
                            200,
                            &json!({
                                "api": 2,
                                "state": "linked",
                                "trial": trial_grant()
                            })
                            .to_string(),
                        )
                    }
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![FakeWindowAction::Navigate(vec![
            "https://acq.test/3ds?sid=s42".to_string(),
            "https://pay.scnative.dev/bind-ok".to_string(),
        ])],
        Some(fetch.clone()),
    )
    .await;

    rig.sign_in().await;
    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_ru", "trial": true, "for_checkout": false }),
    )
    .await;

    let view: PayCardLinkView = rig.slice(CARD_LINK_KEY);
    assert_eq!(view.phase, PayCardLinkPhase::Form);

    rig.call(
        "pay.card_link_submit",
        json!({ "number": "4242424242424240", "expiry": "12/30", "cvv": "737" }),
    )
    .await;
    let bad: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Form && v.invalid_fields.contains(&PayCardField::Number)
        })
        .await;
    assert_eq!(bad.invalid_fields, vec![PayCardField::Number]);

    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.call(
        "pay.card_link_submit",
        json!({ "number": "4242424242424242", "expiry": "12/30", "cvv": "737" }),
    )
    .await;

    rig.window.wait_open().await;
    assert_eq!(rig.window.opened(), vec!["https://acq.test/3ds?sid=s42"]);
    assert_eq!(fetch.urls(), vec!["https://acq.test/init"]);

    rig.clock.wait_sleep(CARD_POLL_MS).await;
    rig.clock.advance(CARD_POLL_MS);
    rig.clock.wait_sleep(CARD_POLL_MS).await;
    rig.clock.advance(CARD_POLL_MS);

    let done: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Linked
        })
        .await;
    assert!(matches!(
        done.trial_outcome,
        Some(PayTrialOutcome::Granted { .. })
    ));

    rig.wait_auth_premium(true).await;
}

#[tokio::test]
async fn card_link_token_flow_retry_same_and_cancel() {
    let token_attempt = Arc::new(AtomicUsize::new(0));
    let attempt_h = token_attempt.clone();
    let canceled = Arc::new(AtomicBool::new(false));
    let canceled_h = canceled.clone();
    let bundle = token_card_bundle();

    let fetch = ScriptedFetch::new(|_| Response {
        status: 200,
        body: b"{}".to_vec(),
        error: None,
    });

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds/start" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "state": "open",
                        "session_id": 99,
                        "method": "card_intl",
                        "flow": "card_form",
                        "expires_at": START_SECS + 600,
                        "runner": { "bundle": bundle, "params": {} }
                    })
                    .to_string(),
                ),
                "/api/binds/token" => {
                    let n = attempt_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(200, r#"{"api":2,"state":"failed","reason":"declined"}"#)
                    } else {
                        Reply::json(200, r#"{"api":2,"state":"linked"}"#)
                    }
                }
                "/api/binds/cancel" => {
                    canceled_h.store(true, Ordering::SeqCst);
                    Reply::json(200, &binds_payload("none", "none").to_string())
                }
                _ => Reply::json(200, "{}"),
            }
        },
        vec![],
        Some(fetch),
    )
    .await;

    rig.sign_in().await;
    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_intl", "trial": false, "for_checkout": false }),
    )
    .await;
    rig.call(
        "pay.card_link_submit",
        json!({ "number": "4242424242424242", "expiry": "12/30", "cvv": "737" }),
    )
    .await;

    let failed: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Failed
        })
        .await;
    assert_eq!(failed.held_last4.as_deref(), Some("4242"));

    rig.call("pay.card_link_retry", json!({ "mode": "same" }))
        .await;
    let done: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Linked
        })
        .await;
    assert_eq!(done.held_last4, None);

    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_intl", "trial": false, "for_checkout": false }),
    )
    .await;
    rig.call("pay.card_link_cancel", json!(null)).await;
    assert!(canceled.load(Ordering::SeqCst));
    let idle: PayCardLinkView = rig.slice(CARD_LINK_KEY);
    assert_eq!(idle.phase, PayCardLinkPhase::Idle);
}
