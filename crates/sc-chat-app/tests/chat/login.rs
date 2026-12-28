use std::time::Duration;

use sc_chat::testkit::Step;
use serde_json::{Value, json};

use crate::support::{Rig, TestVault};

const REQUEST: &str = "7c0c5f7e-0000-4000-8000-000000000001";
const PAGE: &str = "https://secure.soundcloud.com/authorize";

fn script_login(rig: &Rig) {
    rig.server.json(
        "GET",
        "/auth/login",
        json!({"url": PAGE, "loginRequestId": REQUEST}),
    );
    rig.server.json(
        "GET",
        "/auth/login/status",
        json!({"status": "pending", "step": "token"}),
    );
}

async fn login(rig: &Rig, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    rig.until("login.state", what, done).await
}

async fn poll(rig: &Rig) {
    tokio::time::timeout(Duration::from_secs(10), rig.link_clock.fire())
        .await
        .expect("nobody is waiting on the clock");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_login_opens_the_browser_and_signs_the_app_in() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    script_login(&rig);
    rig.server.json(
        "GET",
        "/auth/login/status",
        json!({"status": "completed", "sessionId": "chat-session", "username": "loli"}),
    );
    rig.script_ready();

    rig.call("chat.login_begin", Value::Null).await;

    let waiting = login(&rig, "waiting for the browser", |login| {
        login["phase"] == "waiting"
    })
    .await;
    assert_eq!(waiting["url"], PAGE);
    assert_eq!(waiting["browser_failed"], false);
    assert_eq!(waiting["sealed"], true);
    assert_eq!(rig.opened.urls(), vec![PAGE.to_owned()]);

    poll(&rig).await;
    login(&rig, "the token step", |login| login["stage"] == "token").await;
    poll(&rig).await;
    login(&rig, "the login is done", |login| login["phase"] == "done").await;
    assert_eq!(rig.auth.token().borrow().as_deref(), Some("chat-session"));
    rig.phase("ready").await;

    let lanes = rig.origin.lanes();
    let auth: Vec<_> = lanes
        .iter()
        .filter(|lane| lane.path.starts_with("/auth/"))
        .collect();
    assert_eq!(auth.len(), 3);
    assert!(auth.iter().all(|lane| lane.outer == "/auth/x"));
    assert!(
        lanes
            .iter()
            .filter(|lane| lane.path.starts_with("/chat/"))
            .all(|lane| lane.outer == "/chat/x")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_login_stops_polling() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    script_login(&rig);

    rig.call("chat.login_begin", Value::Null).await;
    login(&rig, "waiting", |login| login["phase"] == "waiting").await;

    rig.call("chat.login_cancel", Value::Null).await;
    let idle = login(&rig, "idle again", |login| login["phase"] == "idle").await;
    assert_eq!(idle["url"], Value::Null);
    rig.link_clock.advance(700);
    assert_eq!(rig.server.calls_to("GET", "/auth/login/status").len(), 0);
    assert_eq!(rig.server.left("GET", "/auth/login/status"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_logout_ends_a_running_chat_login() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    script_login(&rig);
    rig.call("chat.login_begin", Value::Null).await;
    login(&rig, "waiting", |login| login["phase"] == "waiting").await;
    rig.server
        .on("DELETE", "/chat/devices/me", Step::Empty(204, Vec::new()));

    rig.call("chat.logout", Value::Null).await;

    login(&rig, "idle again", |login| login["phase"] == "idle").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_login_keeps_its_keychain_refusal_visible() {
    let rig = Rig::with(TestVault::denying()).await;
    rig.phase("signed_out").await;

    rig.call("chat.login_begin", Value::Null).await;

    let shown = login(&rig, "the keychain phase", |login| {
        login["phase"] == "keychain"
    })
    .await;
    assert_eq!(shown["keychain"], "denied");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_login_provider_is_refused() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;

    let error = rig
        .app
        .dispatch("chat.login_begin", json!({ "provider": "myspace" }))
        .await
        .unwrap_err();

    assert_eq!(format!("{error:?}").contains("bad_provider"), true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_login_runs_as_a_relogin_and_cancel_clears_it() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;

    rig.call("chat.login_begin", json!({ "provider": " Discord " }))
        .await;
    let started: Value = rig
        .until("login.provider", "relogin started", |view: &Value| {
            view["mode"] == "relogin" && view["provider"] == "discord"
        })
        .await;
    assert_ne!(started["phase"], "idle");

    rig.call("chat.login_begin", json!({ "provider": "soundcloud" }))
        .await;
    rig.until("login.provider", "provider idle", |view: &Value| {
        view["phase"] == "idle"
    })
    .await;
    rig.call("chat.login_begin", Value::Null).await;
    rig.call("chat.login_cancel", Value::Null).await;
}
