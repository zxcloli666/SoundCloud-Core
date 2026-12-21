use crate::common;

use std::sync::atomic::Ordering;

use sc_api::testing::Reply;
use serde_json::{Value, json};

use common::{NOW, Rig, ok, refused, rig, rig_with};

const ID: &str = "9f8e1d3a-0000-4000-8000-000000000001";
const URL: &str = "https://api.test/authorize?state=s1";

fn begin() -> Reply {
    ok(&json!({ "url": URL, "loginRequestId": ID }).to_string())
}

fn status(body: Value) -> Reply {
    ok(&body.to_string())
}

fn pending(step: Option<&str>) -> Reply {
    status(json!({ "status": "pending", "step": step }))
}

async fn waiting(rig: &Rig) -> Value {
    rig.until("login.state", "waiting", |view| view["phase"] == "waiting")
        .await
}

#[tokio::test]
async fn a_browser_login_opens_the_page_polls_and_hands_the_session_to_auth() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend.on(
        "GET",
        "/auth/login/status",
        [
            pending(None),
            pending(Some("token")),
            pending(Some("extract")),
            status(json!({ "status": "completed", "sessionId": "session-1" })),
        ],
    );

    rig.call("login.start", json!({})).await;
    let shown = waiting(&rig).await;
    assert_eq!(shown["url"], URL);
    assert_eq!(shown["browser_failed"], false);
    assert_eq!(rig.opened(), [URL]);
    assert_eq!(
        rig.hits("GET", "/auth/login")[0].header("x-session-id"),
        None
    );

    rig.fire().await;
    rig.fire().await;
    rig.until("login.state", "token step", |view| view["stage"] == "token")
        .await;
    rig.fire().await;
    rig.until("login.state", "extract step", |view| {
        view["stage"] == "extract"
    })
    .await;
    rig.fire().await;
    rig.until("login.state", "done", |view| view["phase"] == "done")
        .await;
    rig.until_token("kept", "session-1").await;
    assert_eq!(rig.clock.now(), NOW + 4 * 700);
    assert_eq!(rig.hits("GET", "/auth/login/status").len(), 4);
    assert_eq!(
        rig.hits("GET", "/auth/login/status")[0].path,
        format!("/auth/login/status?id={ID}")
    );
}

#[tokio::test]
async fn a_relogin_sends_the_session_header_so_the_session_id_stays() {
    let rig = rig_with(None, Some("old-session")).await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    assert_eq!(
        rig.hits("GET", "/auth/login")[0].header("x-session-id"),
        Some("old-session")
    );
}

#[tokio::test]
async fn cancel_stops_the_polling_and_clears_the_slice() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend.on("GET", "/auth/login/status", [pending(None)]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;

    rig.call("login.cancel", Value::Null).await;
    let idle = rig.slice("login.state");
    assert_eq!(idle["phase"], "idle");
    assert_eq!(idle["url"], Value::Null);
    rig.fire().await;
    rig.call("login.retry", Value::Null).await;
    rig.until("login.state", "a new login", |view| view["phase"] != "idle")
        .await;
    assert_eq!(rig.hits("GET", "/auth/login/status").len(), 0);
}

#[tokio::test]
async fn each_start_failure_has_its_own_kind() {
    let rig = rig().await;
    let cases = [
        (
            refused(429, r#"{"message":"slow"}"#).header("retry-after", "30"),
            "limited",
            json!(30),
        ),
        (refused(503, "busy"), "limited", Value::Null),
        (refused(502, "bad gateway"), "unreachable", Value::Null),
        (
            refused(400, r#"{"message":"no way"}"#),
            "failed",
            Value::Null,
        ),
    ];
    for (reply, kind, retry) in cases {
        rig.backend.on("GET", "/auth/login", [reply]);
        rig.call("login.start", json!({})).await;
        let failed = rig
            .until("login.state", "failed", |view| view["phase"] == "failed")
            .await;
        assert_eq!(failed["error"]["kind"], kind);
        assert_eq!(failed["error"]["retry_after_s"], retry);
        rig.call("login.cancel", Value::Null).await;
    }
    rig.backend.on(
        "GET",
        "/auth/login",
        [refused(400, r#"{"message":"no way"}"#)],
    );
    rig.call("login.start", json!({})).await;
    let failed = rig
        .until("login.state", "failed", |view| view["phase"] == "failed")
        .await;
    assert_eq!(failed["error"]["message"], "no way");
}

#[tokio::test]
async fn the_server_verdicts_and_the_ttl_end_the_login() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    let verdicts = [
        (
            json!({ "status": "failed", "error": "denied" }),
            "failed",
            json!("denied"),
        ),
        (json!({ "status": "expired" }), "expired", Value::Null),
        (json!({ "status": "completed" }), "failed", Value::Null),
    ];
    for (body, kind, message) in verdicts {
        rig.backend.on("GET", "/auth/login/status", [status(body)]);
        rig.call("login.start", json!({})).await;
        waiting(&rig).await;
        rig.fire().await;
        let failed = rig
            .until("login.state", "failed", |view| view["phase"] == "failed")
            .await;
        assert_eq!(failed["error"]["kind"], kind);
        assert_eq!(failed["error"]["message"], message);
        rig.call("login.cancel", Value::Null).await;
    }

    rig.backend.on("GET", "/auth/login/status", [pending(None)]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    rig.jump(15 * 60_000 + 1).await;
    let failed = rig
        .until("login.state", "ttl", |view| view["phase"] == "failed")
        .await;
    assert_eq!(failed["error"]["kind"], "expired");
}

#[tokio::test]
async fn an_unreachable_server_stalls_the_login_and_a_good_answer_recovers_it() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend
        .on("GET", "/auth/login/status", [refused(502, "down")]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    rig.fire().await;
    rig.jump(15_000).await;
    let stalled = rig
        .until("login.state", "stalled", |view| view["phase"] == "stalled")
        .await;
    assert_eq!(stalled["error"]["kind"], "unreachable");

    rig.backend
        .on("GET", "/auth/login/status", [pending(Some("token"))]);
    rig.fire().await;
    let back = rig
        .until("login.state", "back", |view| view["phase"] == "waiting")
        .await;
    assert_eq!(back["error"], Value::Null);
    assert_eq!(rig.clock.now(), NOW + 700 + 15_000 + 5_000);
}

#[tokio::test]
async fn retry_while_stalled_polls_at_once() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend
        .on("GET", "/auth/login/status", [refused(502, "down")]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    rig.fire().await;
    rig.jump(15_000).await;
    rig.until("login.state", "stalled", |view| view["phase"] == "stalled")
        .await;

    rig.backend.on(
        "GET",
        "/auth/login/status",
        [status(
            json!({ "status": "completed", "sessionId": "session-2" }),
        )],
    );
    rig.call("login.retry", Value::Null).await;
    rig.until_token("kept", "session-2").await;
    rig.until("login.state", "done", |view| view["phase"] == "done")
        .await;
}

#[tokio::test]
async fn a_closed_browser_and_a_slow_callback_are_shown_and_reopen_asks_again() {
    let rig = rig().await;
    rig.opener.failing.store(true, Ordering::SeqCst);
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend.on("GET", "/auth/login/status", [pending(None)]);
    rig.call("login.start", json!({})).await;
    let shown = waiting(&rig).await;
    assert_eq!(shown["browser_failed"], true);

    rig.opener.failing.store(false, Ordering::SeqCst);
    rig.call("login.reopen", Value::Null).await;
    assert_eq!(rig.opened(), [URL, URL]);

    rig.jump(60_000).await;
    let slow = rig
        .until("login.state", "slow", |view| view["callback_slow"] == true)
        .await;
    assert_eq!(slow["stage"], Value::Null);
    rig.backend
        .on("GET", "/auth/login/status", [pending(Some("token"))]);
    rig.fire().await;
    rig.until("login.state", "step", |view| {
        view["callback_slow"] == false && view["stage"] == "token"
    })
    .await;
}

#[tokio::test]
async fn a_moved_redirect_replaces_the_link_and_clears_the_step() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend.on(
        "GET",
        "/auth/login/status",
        [
            pending(Some("token")),
            status(json!({ "status": "pending", "redirectUrl": "https://api2.test/go" })),
        ],
    );
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    rig.fire().await;
    rig.until("login.state", "token", |view| view["stage"] == "token")
        .await;
    rig.fire().await;
    let moved = rig
        .until("login.state", "moved", |view| {
            view["url"] == "https://api2.test/go"
        })
        .await;
    assert_eq!(moved["stage"], Value::Null);
}

#[tokio::test]
async fn a_poll_that_changes_nothing_does_not_write_the_slice() {
    let rig = rig().await;
    rig.backend.on("GET", "/auth/login", [begin()]);
    rig.backend
        .on("GET", "/auth/login/status", [pending(Some("token"))]);
    rig.call("login.start", json!({})).await;
    waiting(&rig).await;
    rig.fire().await;
    rig.until("login.state", "token", |view| view["stage"] == "token")
        .await;
    let version = rig.version("login.state");
    for round in 2..=4 {
        rig.fire().await;
        let hits = || rig.hits("GET", "/auth/login/status").len();
        let mut spins = 0;
        while hits() < round {
            tokio::task::yield_now().await;
            spins += 1;
            assert!(spins < 100_000, "the poll never came");
        }
    }
    rig.fire().await;
    assert_eq!(rig.version("login.state"), version);
}
