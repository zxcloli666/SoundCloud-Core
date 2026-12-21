use crate::common;

use std::sync::Arc;

use sc_chat::{
    ChatError, LinkClaimed, LinkMode, LoginBegin, LoginPoll, LoginState, LoginStep, LoginTarget,
};
use serde_json::{Value, json};

use common::{FakeSealed, TOKEN, ok, rig_with};

const ID: &str = "9f8e1d3a-0000-4000-8000-000000000001";

async fn waiting(rig: &common::Rig) -> Value {
    rig.until("login.state", "waiting", |view| view["phase"] == "waiting")
        .await
}

fn begin() -> sc_api::testing::Reply {
    ok(&json!({ "url": "https://api.test/authorize?state=s1", "loginRequestId": ID }).to_string())
}

fn sealed_begin() -> LoginBegin {
    LoginBegin {
        url: "https://sealed.test/go".into(),
        login_request_id: ID.into(),
    }
}

fn sealed_poll(status: LoginState, session: Option<&str>) -> LoginPoll {
    LoginPoll {
        status,
        step: Some(LoginStep::Token),
        session_id: session.map(str::to_owned),
        username: None,
        error: None,
        redirect_url: None,
    }
}

#[tokio::test]
async fn the_sealed_relogin_runs_through_the_chat_channel_and_keeps_the_session() {
    let sealed = Arc::new(FakeSealed::default());
    sealed.begins.lock().unwrap().push_back(Ok(sealed_begin()));
    sealed
        .login_polls
        .lock()
        .unwrap()
        .push_back(Ok(sealed_poll(LoginState::Completed, Some("sealed-1"))));
    let rig = rig_with(Some(sealed.clone()), Some("old-session")).await;

    rig.call("login.start", json!({ "sealed_only": true }))
        .await;
    let shown = waiting(&rig).await;
    assert_eq!(shown["sealed"], true);
    assert_eq!(rig.opened(), ["https://sealed.test/go"]);
    assert_eq!(*sealed.targets.lock().unwrap(), [LoginTarget::Current]);
    rig.fire().await;
    rig.until("login.state", "done", |view| view["phase"] == "done")
        .await;
    rig.until_token("kept", "sealed-1").await;
    assert_eq!(rig.hits("GET", "/auth/login").len(), 0);
    assert_eq!(rig.hits("GET", "/auth/login/status").len(), 0);
}

#[tokio::test]
async fn a_logged_out_sealed_login_asks_for_a_fresh_target_and_cancel_reaches_the_lane() {
    let sealed = Arc::new(FakeSealed::default());
    sealed.begins.lock().unwrap().push_back(Ok(sealed_begin()));
    sealed
        .login_polls
        .lock()
        .unwrap()
        .push_back(Ok(sealed_poll(LoginState::Pending, None)));
    let rig = rig_with(Some(sealed.clone()), None).await;
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    assert_eq!(*sealed.targets.lock().unwrap(), [LoginTarget::Fresh]);
    let before = sealed.cancels();
    rig.call("login.cancel", Value::Null).await;
    assert_eq!(sealed.cancels(), before + 1);
}

#[tokio::test]
async fn a_sealed_failure_is_not_hidden_and_a_disabled_one_falls_back_to_plain() {
    let sealed = Arc::new(FakeSealed::default());
    let rig = rig_with(Some(sealed.clone()), None).await;
    rig.backend.on("GET", "/auth/login", [begin()]);

    let errors = [
        (ChatError::KeychainDenied, "keychain", "denied"),
        (ChatError::Keychain, "keychain", "unavailable"),
    ];
    for (error, phase, reason) in errors {
        *sealed.begins.lock().unwrap() = [Err(error)].into();
        rig.call("login.start", json!({ "sealed_only": true }))
            .await;
        let shown = rig
            .until("login.state", phase, |view| view["phase"] == phase)
            .await;
        assert_eq!(shown["keychain"], reason);
        rig.call("login.cancel", Value::Null).await;
    }

    *sealed.begins.lock().unwrap() = [Err(ChatError::Busy { retry_ms: 2_500 })].into();
    rig.call("login.start", json!({})).await;
    let busy = rig
        .until("login.state", "limited", |view| view["phase"] == "failed")
        .await;
    assert_eq!(busy["error"]["kind"], "limited");
    assert_eq!(busy["error"]["retry_after_s"], 3);

    *sealed.begins.lock().unwrap() = [Err(ChatError::Disabled)].into();
    rig.call("login.start", json!({ "sealed_only": true }))
        .await;
    let only = rig
        .until("login.state", "unavailable", |view| {
            view["phase"] == "failed"
        })
        .await;
    assert_eq!(only["error"]["kind"], "unreachable");
    assert_eq!(rig.hits("GET", "/auth/login").len(), 0);

    rig.call("login.start", json!({})).await;
    let plain = waiting(&rig).await;
    assert_eq!(plain["sealed"], false);
    assert_eq!(rig.hits("GET", "/auth/login").len(), 1);

    *sealed.begins.lock().unwrap() = [Ok(sealed_begin())].into();
    rig.call("login.start", json!({ "plain": true })).await;
    rig.until("login.state", "plain again", |view| {
        view["phase"] == "waiting" && view["sealed"] == false
    })
    .await;
    assert_eq!(rig.hits("GET", "/auth/login").len(), 2);
}

#[tokio::test]
async fn a_sealed_push_code_claims_through_the_chat_channel_and_signs_in() {
    let sealed = Arc::new(FakeSealed::default());
    sealed.claims.lock().unwrap().push_back(Ok(LinkClaimed {
        session_id: "sealed-push-1".into(),
        mode: LinkMode::Push,
    }));
    let rig = rig_with(Some(sealed.clone()), None).await;

    rig.call(
        "link.approve_scan",
        json!({ "text": format!("scd://link?token={TOKEN}&mode=push") }),
    )
    .await;
    let ready = rig.slice("link.approve");
    assert_eq!(ready["status"], "ready");
    assert_eq!(ready["mode"], "push");
    assert_eq!(ready["replaces"], false);

    rig.call("link.approve_confirm", Value::Null).await;
    assert_eq!(rig.slice("link.approve")["status"], "done");
    rig.until_token("kept", "sealed-push-1").await;
    assert_eq!(rig.hits("POST", "/auth/link/claim").len(), 0);
}
