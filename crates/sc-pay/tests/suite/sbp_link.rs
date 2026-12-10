use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::fixtures::{binds_payload, subscription_payload, trial_available, trial_grant};
use common::{Rig, START_SECS};
use sc_api::testing::Reply;
use sc_app::Change;
use sc_pay::{
    PaySbpLinkPhase, PaySbpLinkView, PayTrialOutcome, PayTrialRefusal, SBP_LINK_KEY, SBP_POLL_MS,
};
use serde_json::{Value, json};

#[tokio::test]
async fn sbp_bind_trial_grant_refusal_and_cancel() {
    let mode = Arc::new(AtomicUsize::new(0));
    let mode_h = mode.clone();
    let steps = Arc::new(AtomicUsize::new(0));
    let steps_h = steps.clone();
    let canceled = Arc::new(AtomicBool::new(false));
    let canceled_h = canceled.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/binds" => Reply::json(200, &binds_payload("none", "linked").to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(true, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds/start" => match mode_h.load(Ordering::SeqCst) {
                    0 => Reply::json(
                        200,
                        &json!({
                            "api": 2,
                            "state": "open",
                            "session_id": 77,
                            "method": "sbp",
                            "flow": "qr",
                            "expires_at": START_SECS + 300,
                            "qr": { "uri": "https://qr.nspk.ru/bind-77", "png": "" }
                        })
                        .to_string(),
                    ),
                    1 => Reply::json(409, r#"{"message":"trial_device_used"}"#),
                    _ => Reply::json(
                        200,
                        &json!({
                            "api": 2,
                            "state": "open",
                            "session_id": 78,
                            "method": "sbp",
                            "flow": "qr",
                            "expires_at": START_SECS + 300,
                            "qr": { "uri": "https://qr.nspk.ru/bind-78", "png": "" }
                        })
                        .to_string(),
                    ),
                },
                "/api/binds/step" => {
                    let n = steps_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(200, r#"{"api":2,"state":"pending"}"#)
                    } else {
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
                "/api/binds/cancel" => {
                    canceled_h.store(true, Ordering::SeqCst);
                    Reply::json(200, &binds_payload("none", "none").to_string())
                }
                _ => Reply::json(200, "{}"),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": true, "for_checkout": false }),
    )
    .await;

    let waiting: PaySbpLinkView = rig.slice(SBP_LINK_KEY);
    assert_eq!(waiting.phase, PaySbpLinkPhase::Waiting);
    assert!(waiting.qr_matrix.is_some());

    rig.clock.wait_sleep(SBP_POLL_MS).await;
    rig.clock.advance(SBP_POLL_MS);
    rig.clock.wait_sleep(SBP_POLL_MS).await;
    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.clock.advance(SBP_POLL_MS);

    let linked: PaySbpLinkView = rig
        .wait_slice(SBP_LINK_KEY, |v: &PaySbpLinkView| {
            v.phase == PaySbpLinkPhase::Linked
        })
        .await;
    assert!(matches!(
        linked.trial_outcome,
        Some(PayTrialOutcome::Granted { .. })
    ));

    rig.wait_auth_premium(true).await;

    mode.store(1, Ordering::SeqCst);
    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": true, "for_checkout": false }),
    )
    .await;
    let refused: PaySbpLinkView = rig.slice(SBP_LINK_KEY);
    assert_eq!(refused.phase, PaySbpLinkPhase::Refused);
    assert_eq!(refused.trial_refusal, Some(PayTrialRefusal::DeviceUsed));

    mode.store(2, Ordering::SeqCst);
    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": false, "for_checkout": false }),
    )
    .await;
    rig.call("pay.sbp_link_cancel", json!(null)).await;
    assert!(canceled.load(Ordering::SeqCst));
    let idle: PaySbpLinkView = rig.slice(SBP_LINK_KEY);
    assert_eq!(idle.phase, PaySbpLinkPhase::Idle);
}

#[tokio::test]
async fn sbp_qr_rotation_replaces_matrix_once_and_skips_same_uri() {
    let step_n = Arc::new(AtomicUsize::new(0));
    let step_h = step_n.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/binds/start" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "state": "open",
                        "session_id": 88,
                        "method": "sbp",
                        "flow": "qr",
                        "expires_at": START_SECS + 300,
                        "qr": { "uri": "https://qr.nspk.ru/rot-1", "png": "" }
                    })
                    .to_string(),
                ),
                "/api/binds/step" => {
                    let _ = step_h.fetch_add(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &json!({
                            "api": 2,
                            "state": "pending",
                            "qr": { "uri": "https://qr.nspk.ru/rot-2", "png": "" }
                        })
                        .to_string(),
                    )
                }
                _ => Reply::json(200, "{}"),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call(
        "pay.sbp_link_start",
        json!({ "method": "sbp", "trial": false, "for_checkout": false }),
    )
    .await;

    let first: PaySbpLinkView = rig.slice(SBP_LINK_KEY);
    assert_eq!(first.qr_uri.as_deref(), Some("https://qr.nspk.ru/rot-1"));

    let mut rx = rig.app.store().bus().subscribe();
    let count_sbp = |rx: &mut tokio::sync::broadcast::Receiver<Change>| -> usize {
        let mut n = 0;
        while let Ok(msg) = rx.try_recv() {
            if let Change::Slice(s) = msg
                && s.key.as_ref() == SBP_LINK_KEY
            {
                n += 1;
            }
        }
        n
    };

    rig.clock.wait_sleep(SBP_POLL_MS).await;
    rig.clock.advance(SBP_POLL_MS);
    let rotated: PaySbpLinkView = rig
        .wait_slice(SBP_LINK_KEY, |v: &PaySbpLinkView| {
            v.qr_uri.as_deref() == Some("https://qr.nspk.ru/rot-2")
        })
        .await;
    assert_ne!(rotated.qr_matrix, first.qr_matrix);
    assert_eq!(count_sbp(&mut rx), 1);

    rig.clock.wait_sleep(SBP_POLL_MS).await;
    rig.clock.advance(SBP_POLL_MS);
    rig.clock.wait_sleep(SBP_POLL_MS).await;
    assert_eq!(step_n.load(Ordering::SeqCst), 2);
    assert_eq!(count_sbp(&mut rx), 0);
}
