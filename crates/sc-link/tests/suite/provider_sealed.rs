use crate::common;

use std::sync::Arc;

use sc_chat::{ChatError, LoginBegin, LoginPoll, LoginState, LoginTarget};
use sc_link::PROVIDER_KEY;
use serde_json::{Value, json};

use common::{FakeSealed, ok, rig_with};

const ID: &str = "9f8e1d3a-0000-4000-8000-000000000002";

fn begun() -> LoginBegin {
    LoginBegin {
        url: "https://sealed.test/provider".into(),
        login_request_id: ID.into(),
    }
}

fn poll(status: LoginState, session: Option<&str>) -> LoginPoll {
    LoginPoll {
        status,
        step: None,
        session_id: session.map(str::to_owned),
        username: None,
        error: None,
        redirect_url: None,
    }
}

async fn provider(rig: &common::Rig, what: &str, phase: &'static str) -> Value {
    rig.until(PROVIDER_KEY, what, move |view| view["phase"] == phase)
        .await
}

#[tokio::test]
async fn a_fresh_provider_login_goes_through_the_sealed_channel() {
    let sealed = Arc::new(FakeSealed::default());
    sealed
        .provider_begins
        .lock()
        .unwrap()
        .push_back(Ok(begun()));
    sealed
        .provider_polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(LoginState::Completed, Some("fresh-1"))));
    let rig = rig_with(Some(sealed.clone()), None).await;

    rig.call(
        "login.start_provider",
        json!({ "provider": "google", "mode": "login" }),
    )
    .await;
    provider(&rig, "done", "done").await;

    rig.until_token("signed in", "fresh-1").await;
    assert_eq!(
        *sealed.providers.lock().unwrap(),
        [("google".to_owned(), LoginTarget::Fresh)]
    );
    assert_eq!(rig.hits("POST", "/auth/providers/google/start").len(), 0);
    assert_eq!(rig.slice(PROVIDER_KEY)["sealed"], true);
}

#[tokio::test]
async fn a_disabled_sealed_channel_falls_back_to_the_plain_provider_start() {
    let sealed = Arc::new(FakeSealed::default());
    sealed
        .provider_begins
        .lock()
        .unwrap()
        .push_back(Err(ChatError::Disabled));
    let rig = rig_with(Some(sealed), None).await;
    rig.backend.on(
        "POST",
        "/auth/providers/google/start",
        [ok(
            &json!({ "url": "https://api.test/g", "loginRequestId": ID }).to_string(),
        )],
    );
    rig.backend.on(
        "GET",
        "/auth/providers/status",
        [ok(
            &json!({ "status": "completed", "sessionId": "plain-1" }).to_string(),
        )],
    );
    rig.backend.on("GET", "/me/account", [ok("{}")]);

    rig.call(
        "login.start_provider",
        json!({ "provider": "google", "mode": "login" }),
    )
    .await;
    provider(&rig, "done", "done").await;

    rig.until_token("signed in", "plain-1").await;
    let sent: Value =
        serde_json::from_str(&rig.hits("POST", "/auth/providers/google/start")[0].body).unwrap();
    assert_eq!(sent, json!({ "mode": "login" }));
    assert_eq!(rig.slice(PROVIDER_KEY)["sealed"], false);
}

#[tokio::test]
async fn a_provider_relogin_uses_the_current_session_and_swaps_the_token() {
    let sealed = Arc::new(FakeSealed::default());
    sealed
        .provider_begins
        .lock()
        .unwrap()
        .push_back(Ok(begun()));
    sealed
        .provider_polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(LoginState::Completed, Some("relogin-1"))));
    let rig = rig_with(Some(sealed.clone()), Some("old-session")).await;

    rig.call(
        "login.start_provider",
        json!({ "provider": "discord", "mode": "relogin" }),
    )
    .await;
    provider(&rig, "done", "done").await;

    rig.until_token("swapped", "relogin-1").await;
    assert_eq!(
        *sealed.providers.lock().unwrap(),
        [("discord".to_owned(), LoginTarget::Current)]
    );
}

#[tokio::test]
async fn a_provider_relogin_never_falls_back_to_plain() {
    let sealed = Arc::new(FakeSealed::default());
    sealed
        .provider_begins
        .lock()
        .unwrap()
        .push_back(Err(ChatError::Disabled));
    let rig = rig_with(Some(sealed), Some("old-session")).await;

    rig.call(
        "login.start_provider",
        json!({ "provider": "discord", "mode": "relogin" }),
    )
    .await;
    let failed = provider(&rig, "failed", "failed").await;

    assert_eq!(failed["login_error"]["kind"], "unreachable");
    assert_eq!(rig.hits("POST", "/auth/providers/discord/start").len(), 0);
}

#[tokio::test]
async fn cancelling_a_sealed_provider_login_reaches_the_lane() {
    let sealed = Arc::new(FakeSealed::default());
    sealed
        .provider_begins
        .lock()
        .unwrap()
        .push_back(Ok(begun()));
    sealed
        .provider_polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(LoginState::Pending, None)));
    let rig = rig_with(Some(sealed.clone()), Some("old-session")).await;

    rig.call(
        "login.start_provider",
        json!({ "provider": "discord", "mode": "relogin" }),
    )
    .await;
    provider(&rig, "waiting", "waiting").await;
    let before = sealed.cancels();
    rig.call("login.provider_cancel", Value::Null).await;

    assert!(sealed.cancels() > before);
    provider(&rig, "idle", "idle").await;
}
