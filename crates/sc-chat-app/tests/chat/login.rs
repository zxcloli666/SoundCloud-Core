use serde_json::{Value, json};

use crate::support::Rig;

const REQUEST: &str = "7c0c5f7e-0000-4000-8000-000000000001";
const PAGE: &str = "https://secure.soundcloud.com/authorize";
const POLL_MS: u64 = 700;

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
    rig.status(what, |status| done(&status["login"])).await["login"].clone()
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
        login["state"] == "waiting"
    })
    .await;
    assert_eq!(waiting["url"], PAGE);
    assert_eq!(waiting["browserFailed"], false);
    assert_eq!(rig.opened.urls(), vec![PAGE.to_owned()]);

    rig.clock.pass("the first poll", POLL_MS).await;
    login(&rig, "the token step", |login| login["step"] == "token").await;
    rig.clock.pass("the second poll", POLL_MS).await;
    login(&rig, "the login is done", |login| login["state"] == "done").await;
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
    login(&rig, "waiting", |login| login["state"] == "waiting").await;
    rig.clock.napping("the poll pause", POLL_MS).await;

    rig.call("chat.login_cancel", Value::Null).await;
    let idle = login(&rig, "idle again", |login| login["state"] == "idle").await;
    assert_eq!(idle["url"], Value::Null);
    rig.clock.pass("the poll pause ends", POLL_MS).await;
    assert_eq!(rig.server.calls_to("GET", "/auth/login/status").len(), 0);
    assert_eq!(rig.server.left("GET", "/auth/login/status"), 1);
}
