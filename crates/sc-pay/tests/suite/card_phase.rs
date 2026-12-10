use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use common::fixtures::{
    binds_payload, page_card_bundle, plans_payload, shared_none_payload, subscription_payload,
    trial_available,
};
use common::{Rig, START_SECS, ScriptedFetch};
use sc_api::testing::Reply;
use sc_app::Change;
use sc_pay::testing::FakeWindowAction;
use sc_pay::{CARD_LINK_KEY, CARD_POLL_MS, PayCardLinkPhase, PayCardLinkView, PayCardWorkerPhase};
use sc_pay_card::Response;
use serde_json::{Value, json};

#[derive(Default)]
struct SyncGate {
    inner: Mutex<(bool, bool)>,
    cv: Condvar,
}

impl SyncGate {
    fn pause(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.0 = true;
        self.cv.notify_all();
        while !guard.1 {
            guard = self.cv.wait(guard).unwrap();
        }
    }

    fn wait_entered(&self) {
        let mut guard = self.inner.lock().unwrap();
        while !guard.0 {
            guard = self.cv.wait(guard).unwrap();
        }
    }

    fn release(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.1 = true;
        self.cv.notify_all();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn card_link_reports_sending_confirm_linking_and_checking_worker_phases() {
    let linked = Arc::new(AtomicBool::new(false));
    let linked_h = linked.clone();
    let bundle = page_card_bundle();
    let fetch_gate = Arc::new(SyncGate::default());
    let fetch_gate_h = fetch_gate.clone();

    let fetch = ScriptedFetch::new(move |_| {
        fetch_gate_h.pause();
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
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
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
                    if linked_h.load(Ordering::SeqCst) {
                        Reply::json(200, r#"{"api":2,"state":"linked"}"#)
                    } else {
                        Reply::json(200, r#"{"api":2,"state":"pending"}"#)
                    }
                }
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![FakeWindowAction::Navigate(vec![
            "https://acq.test/3ds?sid=s42".to_string(),
            "https://pay.scnative.dev/bind-ok".to_string(),
        ])],
        Some(fetch),
    )
    .await;

    rig.sign_in().await;
    let mut bus = rig.app.store().bus().subscribe();

    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_ru", "trial": false, "for_checkout": false }),
    )
    .await;

    rig.call(
        "pay.card_link_submit",
        json!({ "number": "4242424242424242", "expiry": "12/30", "cvv": "737" }),
    )
    .await;

    let gate_wait = fetch_gate.clone();
    tokio::task::spawn_blocking(move || gate_wait.wait_entered())
        .await
        .unwrap();

    let sending: PayCardLinkView = rig.slice(CARD_LINK_KEY);
    assert_eq!(sending.worker_phase, Some(PayCardWorkerPhase::Sending));

    fetch_gate.release();
    rig.window.wait_open().await;

    for _ in 0..100 {
        rig.clock.wait_sleep(CARD_POLL_MS).await;
        let view: PayCardLinkView = rig.slice(CARD_LINK_KEY);
        if view.worker_phase == Some(PayCardWorkerPhase::Linking) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        rig.clock.advance(CARD_POLL_MS);
    }
    linked.store(true, Ordering::SeqCst);
    rig.clock.advance(CARD_POLL_MS);

    let done: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Linked
        })
        .await;
    assert_eq!(done.worker_phase, None);

    let mut phases = Vec::new();
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && slice.key.as_ref() == CARD_LINK_KEY
        {
            let view: PayCardLinkView = serde_json::from_value((*slice.value).clone()).unwrap();
            if phases.last() != Some(&view.worker_phase) {
                phases.push(view.worker_phase);
            }
        }
    }
    let pos = |phase: Option<PayCardWorkerPhase>| {
        phases
            .iter()
            .position(|seen| *seen == phase)
            .unwrap_or_else(|| panic!("missing worker_phase {phase:?} in {phases:?}"))
    };
    assert!(pos(Some(PayCardWorkerPhase::Sending)) < pos(Some(PayCardWorkerPhase::Confirm)));
    assert!(pos(Some(PayCardWorkerPhase::Confirm)) < pos(Some(PayCardWorkerPhase::Linking)));
    assert_eq!(phases.last(), Some(&None));
}

#[tokio::test]
async fn card_link_reports_checking_worker_phase_when_pending_without_3ds_page() {
    let step_calls = Arc::new(AtomicUsize::new(0));
    let step_h = step_calls.clone();
    let bundle = common::fixtures::token_card_bundle();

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
                        "session_id": 77,
                        "method": "card_intl",
                        "flow": "card_form",
                        "expires_at": START_SECS + 600,
                        "runner": { "bundle": bundle, "params": {} }
                    })
                    .to_string(),
                ),
                "/api/binds/token" => Reply::json(200, r#"{"api":2,"state":"pending"}"#),
                "/api/binds/step" => {
                    let n = step_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(200, r#"{"api":2,"state":"pending"}"#)
                    } else {
                        Reply::json(200, r#"{"api":2,"state":"linked"}"#)
                    }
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

    let checking: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.worker_phase == Some(PayCardWorkerPhase::Checking)
        })
        .await;
    assert_eq!(checking.phase, PayCardLinkPhase::Working);

    rig.clock.wait_sleep(CARD_POLL_MS).await;
    rig.clock.advance(CARD_POLL_MS);
    rig.clock.wait_sleep(CARD_POLL_MS).await;
    rig.clock.advance(CARD_POLL_MS);

    let done: PayCardLinkView = rig
        .wait_slice(CARD_LINK_KEY, |v: &PayCardLinkView| {
            v.phase == PayCardLinkPhase::Linked
        })
        .await;
    assert_eq!(done.worker_phase, None);
}
