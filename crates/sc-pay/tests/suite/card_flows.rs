use crate::common;

use common::fixtures::{card_start_reply, not_found, standard, token_card_bundle};
use common::{Rig, ScriptedFetch, route};
use sc_api::testing::{Gate, Reply};
use sc_pay::{
    CARD_LINK_KEY, PayCardFailure, PayCardField, PayCardLinkPhase, PayCardLinkView, PaySbpFailure,
    PaySbpLinkPhase, PaySbpLinkView, SBP_LINK_KEY,
};
use sc_pay_card::Response;
use serde_json::json;

fn tokenize_ok() -> std::sync::Arc<ScriptedFetch> {
    ScriptedFetch::new(|_| Response {
        status: 200,
        body: b"{}".to_vec(),
        error: None,
    })
}

const CARD: &str = r#"{ "number": "4242424242424242", "expiry": "12/30", "cvv": "737" }"#;

async fn start_and_submit(rig: &Rig) {
    rig.sign_in().await;
    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_intl", "trial": false, "for_checkout": false }),
    )
    .await;
    let card: serde_json::Value = serde_json::from_str(CARD).unwrap();
    rig.call("pay.card_link_submit", card).await;
}

#[tokio::test]
async fn taken_card_token_is_reported_as_in_use() {
    let bundle = token_card_bundle();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/binds/start" => card_start_reply(99, "card_intl", &bundle),
                "/api/binds/token" => Reply::json(409, r#"{"message":"card_token_taken"}"#),
                _ => not_found(),
            })
        },
        vec![],
        Some(tokenize_ok()),
    )
    .await;
    start_and_submit(&rig).await;

    let failed: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Failed
        })
        .await;
    assert_eq!(failed.failure, Some(PayCardFailure::InUse));
}

#[tokio::test]
async fn unsupported_flow_is_reported_as_unavailable_for_card_and_sbp() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/binds/start" => Reply::json(400, r#"{"message":"flow_unsupported"}"#),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;

    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_ru", "trial": false, "for_checkout": false }),
    )
    .await;
    let card: PayCardLinkView = rig.slice(CARD_LINK_KEY);
    assert_eq!(card.phase, PayCardLinkPhase::Failed);
    assert_eq!(card.failure, Some(PayCardFailure::Unavailable));

    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": false, "for_checkout": false }),
    )
    .await;
    let sbp: PaySbpLinkView = rig.slice(SBP_LINK_KEY);
    assert_eq!(sbp.phase, PaySbpLinkPhase::Failed);
    assert_eq!(sbp.failure, Some(PaySbpFailure::Unavailable));
}

#[tokio::test]
async fn double_card_submit_sends_one_token_request() {
    let bundle = token_card_bundle();
    let gate = Gate::closed();
    let held = gate.clone();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/binds/start" => card_start_reply(99, "card_intl", &bundle),
                "/api/binds/token" => {
                    Reply::json(200, r#"{"api":2,"state":"linked"}"#).until(&held)
                }
                _ => not_found(),
            })
        },
        vec![],
        Some(tokenize_ok()),
    )
    .await;
    start_and_submit(&rig).await;
    let card: serde_json::Value = serde_json::from_str(CARD).unwrap();
    rig.call("pay.card_link_submit", card).await;
    gate.open();

    rig.wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
        v.phase == PayCardLinkPhase::Linked
    })
    .await;
    assert_eq!(rig.pay_server.count("/api/binds/token"), 1);
}

#[tokio::test]
async fn card_submit_validates_before_working_with_zero_server_calls() {
    let bundle = token_card_bundle();
    let fetch = tokenize_ok();
    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match path {
                "/api/binds/start" => card_start_reply(51, "card_ru", &bundle),
                "/api/binds/token" | "/api/binds/step" => {
                    Reply::json(200, r#"{"api":2,"state":"pending"}"#)
                }
                _ => not_found(),
            })
        },
        vec![],
        Some(fetch.clone()),
    )
    .await;

    rig.sign_in().await;
    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_ru", "trial": false, "for_checkout": false }),
    )
    .await;
    assert_eq!(
        rig.slice::<PayCardLinkView>(CARD_LINK_KEY).phase,
        PayCardLinkPhase::Form
    );

    for (args, expected) in [
        (
            json!({ "number": "4242424242424240", "expiry": "12/30", "cvv": "737" }),
            PayCardField::Number,
        ),
        (
            json!({ "number": "4242424242424242", "expiry": "01/20", "cvv": "737" }),
            PayCardField::Expiry,
        ),
        (
            json!({ "number": "4242424242424242", "expiry": "12/30", "cvv": "73" }),
            PayCardField::Cvv,
        ),
    ] {
        rig.call("pay.card_link_submit", args).await;
        let view: PayCardLinkView = rig.slice(CARD_LINK_KEY);
        assert_eq!(view.phase, PayCardLinkPhase::Form);
        assert_eq!(view.worker_phase, None);
        assert_eq!(view.invalid_fields, vec![expected]);
        assert_eq!(view.held_last4, None);
    }

    assert_eq!(rig.pay_server.count("/api/binds/token"), 0);
    assert_eq!(rig.pay_server.count("/api/binds/step"), 0);
    assert!(fetch.urls().is_empty());
}
