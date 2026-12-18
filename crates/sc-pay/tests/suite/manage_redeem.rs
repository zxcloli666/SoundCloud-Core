use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, plans_payload, shared_none_payload, subscription_payload, trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::Reply;
use sc_app::Scope;
use sc_pay::{
    BINDS_KEY, NOTICE_EVENT, PayBindsView, PayCodeError, PayCodeKind, PayNotice, PayRedeemFailure,
    PayRedeemView, PaySourceCategory, PayStarStatus, PaySubscriptionView, REDEEM_KEY,
    SUBSCRIPTION_KEY,
};
use sc_rpc::ServerMsg;
use serde_json::{Value, json};

#[tokio::test]
async fn subscription_cancel_bind_remove_and_redeem_codes() {
    let has_premium = Arc::new(AtomicBool::new(true));
    let prem_h = has_premium.clone();
    let redeem_step = Arc::new(AtomicUsize::new(0));
    let redeem_h = redeem_step.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => {
                    let p = prem_h.load(Ordering::SeqCst);
                    let renewal = if p {
                        json!({
                            "method": "card_ru",
                            "at": START_SECS + 5 * 86_400,
                            "amount_minor": 299,
                            "currency": "RUB",
                            "period_days": 30,
                            "relink": false,
                            "needs_confirm": false,
                            "trial": false
                        })
                    } else {
                        Value::Null
                    };
                    Reply::json(
                        200,
                        &subscription_payload(p, renewal, trial_available()).to_string(),
                    )
                }
                "/api/binds" => Reply::json(200, &binds_payload("linked", "none").to_string()),
                "/api/binds/remove" => {
                    prem_h.store(false, Ordering::SeqCst);
                    Reply::json(200, &binds_payload("none", "none").to_string())
                }
                "/api/subscription/cancel" => {
                    prem_h.store(false, Ordering::SeqCst);
                    Reply::json(200, r#"{"api":2,"ok":true,"premium_until":0}"#)
                }
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/redeem" => {
                    let n = redeem_h.fetch_add(1, Ordering::SeqCst);
                    match n {
                        0 => {
                            prem_h.store(true, Ordering::SeqCst);
                            Reply::json(
                                200,
                                &json!({
                                    "ok": true,
                                    "plan_id": "m1",
                                    "period_days": 30,
                                    "premium_until": START_SECS + 30 * 86_400
                                })
                                .to_string(),
                            )
                        }
                        1 => Reply::json(409, r#"{"message":"code_used"}"#),
                        2 => Reply::json(404, r#"{"message":"code_unknown"}"#),
                        3 => Reply::json(403, r#"{"message":"code_revoked"}"#),
                        _ => Reply::json(400, r#"{"message":"code_expired"}"#),
                    }
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(matches!(sub.status, Some(PayStarStatus::Renews { .. })));

    let mut feed = rig.app.feed(Scope::Main);
    feed.subscribe(vec![NOTICE_EVENT.to_string()]);

    rig.catalog_premium.store(false, Ordering::SeqCst);
    rig.call("pay.cancel_subscription", json!({ "method_id": "card_ru" }))
        .await;
    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(!sub.premium);

    let msg = feed.next().await.unwrap();
    match msg {
        ServerMsg::Event(ev) => {
            let notice: PayNotice = serde_json::from_value((*ev.payload).clone()).unwrap();
            assert_eq!(notice, PayNotice::SubscriptionCanceled);
        }
        other => panic!("expected notice event, got {other:?}"),
    }

    rig.call("pay.bind_remove", json!({ "method_id": "card_ru" }))
        .await;
    let binds: PayBindsView = rig.slice(BINDS_KEY);
    assert!(binds.loaded);

    rig.call(
        "pay.redeem_input",
        json!({ "raw": "star-abcd-efgh-jklm-npqr" }),
    )
    .await;
    let redeem: PayRedeemView = rig.slice(REDEEM_KEY);
    assert_eq!(redeem.kind, PayCodeKind::Star);
    assert_eq!(redeem.formatted, "STAR-ABCD-EFGH-JKLM-NPQR");
    assert!(redeem.valid);

    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.call("pay.redeem_submit", json!({})).await;
    let redeem: PayRedeemView = rig.slice(REDEEM_KEY);
    assert!(redeem.last_redeemed.is_some());
    assert_eq!(redeem.error, None);
    rig.wait_auth_premium(true).await;

    for expected in [
        PayRedeemFailure::Used,
        PayRedeemFailure::Unknown,
        PayRedeemFailure::Revoked,
        PayRedeemFailure::Expired,
    ] {
        rig.call(
            "pay.redeem_submit",
            json!({ "code": "STAR-WXYZ-2345-6789-ABCD" }),
        )
        .await;
        let view: PayRedeemView = rig.slice(REDEEM_KEY);
        assert_eq!(view.error, Some(PayCodeError::Redeem(expected)));
    }
}

#[tokio::test]
async fn redeem_updates_subscription_immediately_even_if_refresh_fails() {
    let sub_calls = Arc::new(AtomicUsize::new(0));
    let sub_calls_h = sub_calls.clone();
    let granted_until = START_SECS + 14 * 86_400;

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => {
                    if sub_calls_h.fetch_add(1, Ordering::SeqCst) == 0 {
                        Reply::json(
                            200,
                            &json!({
                                "api": 2,
                                "premium": false,
                                "premium_until": 0,
                                "star_since": null,
                                "last_ended_at": START_SECS - 30 * 86_400,
                                "sources": [
                                    { "category": "trial", "ends_at": START_SECS - 30 * 86_400, "renews": false }
                                ],
                                "renewal": null,
                                "trial": trial_available(),
                                "discord": null
                            })
                            .to_string(),
                        )
                    } else {
                        Reply::json(502, r#"{"message":"upstream_down"}"#)
                    }
                }
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/redeem" => Reply::json(
                    200,
                    &json!({
                        "ok": true,
                        "plan_id": "d7",
                        "period_days": 7,
                        "premium_until": granted_until
                    })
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

    let before: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(!before.premium);
    assert!(before.primary_source.is_none());

    rig.call(
        "pay.redeem_submit",
        json!({ "code": "STAR-AT8Y-S7NF-ZN93-YACK" }),
    )
    .await;

    let after: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(after.premium);
    assert_eq!(after.premium_until, granted_until);
    assert_eq!(after.days_left, 14);
    let primary = after.primary_source.as_ref().expect("code primary source");
    assert_eq!(primary.category, PaySourceCategory::Code);
    assert_eq!(primary.ends_at, granted_until);
    assert!(matches!(
        after.status,
        Some(PayStarStatus::Ends {
            at,
            days: 14,
            trial: false,
            ..
        }) if at == granted_until
    ));
}
