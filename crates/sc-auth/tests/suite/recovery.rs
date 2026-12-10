use crate::common;

use sc_api::testing::Server;
use sc_api::{Call, REFRESH_PATH};
use sc_auth::{AuthChange, RecoveryPhase, RecoveryReason, RenewFailure};
use serde_json::{Value, json};

use common::{Script, USER, drain, ok, rig, settle, status};

fn free() -> Script {
    Script::default().on("/me/subscription", [ok(r#"{"premium":false}"#)])
}

#[tokio::test]
async fn a_401_renews_silently_and_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let main = free()
        .on("/me", [status(401), ok(USER)])
        .on(REFRESH_PATH, [ok("{}")])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;
    let mut changes = rig.auth.subscribe();

    rig.auth.set_session("stale").await.unwrap();
    let session = settle(&rig.auth, |session| session.validated).await;

    assert_eq!(session.user.unwrap().user.username, "loli");
    assert_eq!(session.recovery.phase, RecoveryPhase::Idle);
    assert_eq!(main.count(REFRESH_PATH), 1);
    assert_eq!(main.count("/me"), 2);
    assert_eq!(
        drain(&mut changes),
        [AuthChange::SignedIn, AuthChange::Recovered]
    );
}

#[tokio::test]
async fn a_429_burst_renews_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let main = free()
        .on("/me", [ok(USER)])
        .on("/tracks", [status(429)])
        .on(REFRESH_PATH, [ok("{}")])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;
    rig.auth.set_session("busy").await.unwrap();
    settle(&rig.auth, |session| session.validated).await;
    let mut changes = rig.auth.subscribe();

    for _ in 0..3 {
        let _ = rig.api.call::<Value>(Call::get("/tracks")).await;
    }
    for _ in 0..500 {
        if main.count("/me") == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    assert_eq!(main.count(REFRESH_PATH), 1);
    assert_eq!(main.count("/me"), 2);
    settle(&rig.auth, |session| {
        session.recovery.phase == RecoveryPhase::Idle
    })
    .await;
    assert!(drain(&mut changes).contains(&AuthChange::Recovered));
}

#[tokio::test]
async fn a_refused_refresh_opens_the_modal_and_a_manual_retry_says_dead() {
    let dir = tempfile::tempdir().unwrap();
    let main = free()
        .on("/me", [status(401)])
        .on(REFRESH_PATH, [status(409), status(401)])
        .serve()
        .await;
    let star = free()
        .on("/me", [status(401)])
        .on(REFRESH_PATH, [status(401)])
        .serve()
        .await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("dead").await.unwrap();
    let session = settle(&rig.auth, |session| {
        session.recovery.phase == RecoveryPhase::Modal
    })
    .await;
    assert_eq!(session.recovery.reason, RecoveryReason::Session);
    assert_eq!(session.recovery.failure, None);
    assert_eq!(main.count(REFRESH_PATH), 1);

    rig.app.dispatch("auth.renew", Value::Null).await.unwrap();
    let session = rig.auth.session();
    assert_eq!(session.recovery.phase, RecoveryPhase::Modal);
    assert!(!session.recovery.busy);
    assert_eq!(session.recovery.failure, Some(RenewFailure::Dead));
    assert_eq!(star.count(REFRESH_PATH), 1);

    rig.app.dispatch("auth.dismiss", Value::Null).await.unwrap();
    assert_eq!(rig.auth.session().recovery.phase, RecoveryPhase::Idle);
    assert!(rig.auth.logged_in());
}

#[tokio::test]
async fn an_unreachable_refresh_retries_without_the_modal() {
    let dir = tempfile::tempdir().unwrap();
    let main = free()
        .on("/me", [status(401), ok(USER)])
        .on(REFRESH_PATH, [status(503), ok("{}")])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("waiting").await.unwrap();
    for _ in 0..500 {
        if main.count(REFRESH_PATH) == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let waiting = settle(&rig.auth, |session| {
        session.recovery.phase == RecoveryPhase::Idle
    })
    .await;
    assert!(!waiting.validated);

    let session = settle(&rig.auth, |session| session.validated).await;
    assert_eq!(session.recovery.phase, RecoveryPhase::Idle);
    assert_eq!(main.count(REFRESH_PATH), 2);
}

#[tokio::test]
async fn the_server_can_ask_for_a_relogin_and_the_user_can_close_it() {
    let dir = tempfile::tempdir().unwrap();
    let main = free().on("/me", [ok(USER)]).serve().await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.app
        .dispatch("auth.ask_relogin", json!({ "reason": "writes" }))
        .await
        .unwrap();
    assert_eq!(rig.auth.session().recovery.phase, RecoveryPhase::Idle);

    rig.auth.set_session("t").await.unwrap();
    settle(&rig.auth, |session| session.validated).await;
    rig.app
        .dispatch("auth.ask_relogin", json!({ "reason": "writes" }))
        .await
        .unwrap();
    rig.app
        .dispatch("auth.set_oauth_active", json!({ "active": true }))
        .await
        .unwrap();
    let session = rig.auth.session();
    assert_eq!(session.recovery.phase, RecoveryPhase::Modal);
    assert_eq!(session.recovery.reason, RecoveryReason::Writes);

    rig.app.dispatch("auth.dismiss", Value::Null).await.unwrap();
    assert_eq!(rig.auth.session().recovery.phase, RecoveryPhase::Idle);
    assert!(
        rig.app
            .dispatch("auth.ask_relogin", json!({ "reason": "nope" }))
            .await
            .is_err()
    );
}
