use crate::common;

use std::time::Duration;

use sc_api::Call;
use sc_api::testing::{Reply, Server};
use sc_auth::AuthChange;
use serde_json::Value;

use common::{Script, USER, drain, ok, quiet_for, recv_until, rig, settle, status};

const SUBSCRIPTION: &str = "/me/subscription";

#[tokio::test]
async fn suspicion_waits_out_the_cooldown_but_an_asked_refresh_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on(SUBSCRIPTION, [ok(r#"{"premium":true}"#)])
        .serve()
        .await;
    let star = Script::default()
        .on("/tracks", [status(403)])
        .on(SUBSCRIPTION, [ok(r#"{"premium":true}"#)])
        .serve()
        .await;
    let rig = rig(dir.path(), &main, &star).await;
    rig.auth.set_session("t").await.unwrap();
    settle(&rig.auth, |session| session.premium).await;
    let asked = || main.count(SUBSCRIPTION) + star.count(SUBSCRIPTION);
    assert_eq!(asked(), 1);

    let _ = rig.api.call::<Value>(Call::get("/tracks")).await;
    quiet_for(300).await;
    assert_eq!(asked(), 1);

    let premium = rig.app.dispatch("auth.refresh_premium", Value::Null).await;
    assert_eq!(premium.unwrap(), true);
    assert_eq!(asked(), 2);

    let _ = rig.api.call::<Value>(Call::get("/tracks")).await;
    quiet_for(300).await;
    assert_eq!(asked(), 2);
}

#[tokio::test]
async fn a_lost_subscription_turns_premium_off() {
    let dir = tempfile::tempdir().unwrap();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on(
            SUBSCRIPTION,
            [ok(r#"{"premium":true}"#), ok(r#"{"premium":false}"#)],
        )
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;
    let mut changes = rig.auth.subscribe();
    rig.auth.set_session("t").await.unwrap();
    settle(&rig.auth, |session| session.premium).await;
    assert_eq!(
        recv_until(&mut changes, AuthChange::Premium(true)).await,
        [AuthChange::SignedIn, AuthChange::Premium(true)]
    );

    assert!(!rig.auth.refresh_premium().await);

    assert!(!rig.auth.session().premium);
    assert_eq!(
        rig.api.session().map(|session| session.premium),
        Some(false)
    );
    assert_eq!(
        recv_until(&mut changes, AuthChange::Premium(false)).await,
        [AuthChange::Premium(false)]
    );
}

#[tokio::test]
async fn a_failed_check_keeps_the_known_premium() {
    let dir = tempfile::tempdir().unwrap();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on(SUBSCRIPTION, [ok(r#"{"premium":true}"#), status(503)])
        .serve()
        .await;
    let star = Server::start(|_| status(503)).await;
    let rig = rig(dir.path(), &main, &star).await;
    rig.auth.set_session("t").await.unwrap();
    settle(&rig.auth, |session| session.premium).await;

    assert!(rig.auth.refresh_premium().await);
}

#[tokio::test]
async fn an_answer_for_a_session_that_ended_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on(
            SUBSCRIPTION,
            [Reply::json(200, r#"{"premium":true}"#).after(Duration::from_millis(300))],
        )
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;
    let mut changes = rig.auth.subscribe();

    rig.auth.set_session("short").await.unwrap();
    rig.auth.logout().await;
    quiet_for(600).await;

    assert!(!rig.auth.premium());
    assert_eq!(
        drain(&mut changes),
        [AuthChange::SignedIn, AuthChange::SignedOut]
    );
}
