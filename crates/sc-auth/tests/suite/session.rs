use crate::common;

use std::time::Duration;

use sc_api::testing::Server;
use sc_api::{Call, REFRESH_PATH, Session};
use sc_auth::{AuthChange, RecoveryPhase};
use serde_json::{Value, json};

use common::{Script, USER, drain, ok, recv_until, rig, settle, status};

async fn backend(premium: bool) -> Server {
    Script::default()
        .on("/me", [ok(USER)])
        .on(
            "/me/subscription",
            [ok(&format!(r#"{{"premium":{premium}}}"#))],
        )
        .serve()
        .await
}

#[tokio::test]
async fn signing_in_saves_the_token_loads_the_user_and_premium() {
    let dir = tempfile::tempdir().unwrap();
    let main = backend(true).await;
    let star = backend(true).await;
    let rig = rig(dir.path(), &main, &star).await;
    let mut changes = rig.auth.subscribe();

    rig.app
        .dispatch("auth.set_session", json!({ "token": " fresh " }))
        .await
        .unwrap();
    let session = settle(&rig.auth, |session| session.validated && session.premium).await;

    assert!(session.logged_in);
    assert_eq!(session.user.unwrap().user.username, "loli");
    assert!(session.recovery.signed_in_at > 0);
    assert_eq!(
        recv_until(&mut changes, AuthChange::Premium(true)).await,
        [AuthChange::SignedIn, AuthChange::Premium(true)]
    );
    assert_eq!(
        rig.api.session(),
        Some(Session {
            token: "fresh".to_string(),
            premium: true,
        })
    );
    assert_eq!(main.hits()[0].header("x-session-id"), Some("fresh"));
    let saved = std::fs::read_to_string(dir.path().join("state").join("auth.json")).unwrap();
    assert!(saved.contains("fresh"));

    let status = rig.app.dispatch("auth.status", Value::Null).await.unwrap();
    assert_eq!(status["logged_in"], true);
    assert_eq!(status["premium"], true);
    assert_eq!(status["user"]["username"], "loli");
    assert_eq!(status["recovery"]["phase"], "idle");
    assert!(status.get("token").is_none());

    let _: Value = rig.api.call(Call::get("/tracks")).await.unwrap();
    assert_eq!(star.count("/tracks"), 1);
    assert_eq!(main.count("/tracks"), 0);
}

#[tokio::test]
async fn logging_out_clears_the_session_and_revokes_the_old_token() {
    let dir = tempfile::tempdir().unwrap();
    let main = backend(true).await;
    let star = backend(true).await;
    let rig = rig(dir.path(), &main, &star).await;
    rig.auth.set_session("old").await.unwrap();
    settle(&rig.auth, |session| session.validated && session.premium).await;
    let mut changes = rig.auth.subscribe();

    rig.app.dispatch("auth.logout", Value::Null).await.unwrap();

    let session = rig.auth.session();
    assert!(!session.logged_in);
    assert!(!session.validated);
    assert!(!session.premium);
    assert_eq!(session.user, None);
    assert_eq!(rig.api.session(), None);
    assert_eq!(
        drain(&mut changes),
        [AuthChange::SignedOut, AuthChange::Premium(false)]
    );
    for _ in 0..200 {
        if main.count("/auth/logout") > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let revoke = main
        .hits()
        .into_iter()
        .find(|hit| hit.path == "/auth/logout")
        .unwrap();
    assert_eq!(revoke.method, "POST");
    assert_eq!(revoke.header("x-session-id"), Some("old"));

    rig.app.dispatch("auth.logout", Value::Null).await.unwrap();
    assert!(drain(&mut changes).is_empty());
}

#[tokio::test]
async fn placeholder_tokens_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let main = backend(false).await;
    let star = backend(false).await;
    let rig = rig(dir.path(), &main, &star).await;

    for token in ["", "  ", "null", "undefined"] {
        let refused = rig
            .app
            .dispatch("auth.set_session", json!({ "token": token }))
            .await;
        assert!(refused.is_err(), "{token:?}");
    }
    assert!(!rig.auth.logged_in());
    assert!(main.hits().is_empty());
}

#[tokio::test]
async fn a_network_failure_on_me_keeps_the_local_session() {
    let dir = tempfile::tempdir().unwrap();
    let main = Server::closed().await;
    let star = backend(false).await;
    let rig = common::rig_at(dir.path(), &main, &star.base).await;

    rig.auth.set_session("kept").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;

    assert!(session.logged_in);
    assert!(session.validated);
    assert_eq!(session.user, None);
    assert_eq!(session.recovery.phase, RecoveryPhase::Idle);
}

#[tokio::test]
async fn a_5xx_on_me_settles_validated_while_retrying() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [status(503)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("kept").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;

    assert!(session.logged_in);
    assert!(session.validated);
    assert_eq!(session.user, None);
    assert_eq!(session.recovery.phase, RecoveryPhase::Idle);
    assert_eq!(main.count("/me"), 1);
    assert_eq!(main.count(REFRESH_PATH), 0);
}

#[tokio::test]
async fn a_429_on_me_settles_validated_and_keeps_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [status(429)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("busy").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;

    assert!(session.logged_in);
    assert!(session.validated);
    assert_eq!(session.user, None);
    assert_eq!(session.recovery.phase, RecoveryPhase::Idle);
    assert_eq!(main.count("/me"), 1);
    assert_eq!(main.count(REFRESH_PATH), 0);
}

#[tokio::test]
async fn a_403_on_me_settles_validated_and_starts_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [status(403)])
        .on(REFRESH_PATH, [status(503)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("refused").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;

    assert!(session.logged_in);
    assert!(session.validated);
    assert_eq!(session.user, None);
    for _ in 0..200 {
        if main.count(REFRESH_PATH) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(main.count(REFRESH_PATH), 1);
}

#[tokio::test]
async fn a_5xx_on_me_retries_and_populates_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [status(503), ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("kept").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;
    assert_eq!(session.user, None);
    assert_eq!(main.count("/me"), 1);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if rig.auth.session().user.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let session = rig.auth.session();
    assert_eq!(session.user.unwrap().user.username, "loli");
    assert_eq!(main.count("/me"), 2);
}

#[tokio::test]
async fn auth_status_reloads_a_missing_user_after_previous_load_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [status(429), ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("retry-me").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;
    assert_eq!(session.user, None);
    assert_eq!(main.count("/me"), 1);

    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.app.dispatch("auth.status", Value::Null).await.unwrap();
    let session = settle(&rig.auth, |session| session.user.is_some()).await;
    assert_eq!(session.user.unwrap().user.username, "loli");
    assert_eq!(main.count("/me"), 2);
}
