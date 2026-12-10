use crate::common;

use sc_api::testing::{Gate, Server};
use sc_api::{REFRESH_PATH, Session};
use sc_app::{Feed, Scope};
use sc_auth::{AuthSession, SLICE_KEY};
use sc_rpc::ServerMsg;
use serde_json::{Value, json};
use tokio::sync::watch;

use common::{Script, USER, ok, rig};

async fn wait_slice(
    feed: &mut Feed,
    auth: &sc_auth::Auth,
    check: impl Fn(&AuthSession) -> bool,
) -> AuthSession {
    loop {
        let session = auth.session();
        if check(&session) {
            return session;
        }
        assert!(feed.next().await.is_some());
    }
}

async fn next_token(tokens: &mut watch::Receiver<Option<String>>) -> Option<String> {
    tokens.changed().await.unwrap();
    tokens.borrow_and_update().clone()
}

#[tokio::test]
async fn watch_tracks_sign_in_and_sign_out_and_renew_keeps_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)])
        .on(REFRESH_PATH, [ok(r#"{"state":"connected"}"#)])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;
    let rig = rig(dir.path(), &main, &star).await;
    let mut feed = rig.app.feed(Scope::Main);
    feed.subscribe(vec![SLICE_KEY.to_string()]);
    let mut tokens = rig.auth.token();

    assert_eq!(*tokens.borrow(), None);

    rig.app
        .dispatch("auth.set_session", json!({ "token": "secret-token-1" }))
        .await
        .unwrap();
    assert_eq!(
        next_token(&mut tokens).await.as_deref(),
        Some("secret-token-1")
    );
    assert_eq!(rig.auth.token().borrow().as_deref(), Some("secret-token-1"));

    wait_slice(&mut feed, &rig.auth, |session| session.validated).await;

    let snapshot = rig.app.snapshot(&[SLICE_KEY.to_string()]);
    let slice_json = serde_json::to_string(&snapshot.slices).unwrap();
    assert!(!slice_json.contains("secret-token-1"));
    let rpc_status = rig.app.dispatch("auth.status", Value::Null).await.unwrap();
    assert!(!rpc_status.to_string().contains("secret-token-1"));

    rig.app.dispatch("auth.renew", Value::Null).await.unwrap();
    assert!(main.hits().iter().any(|hit| hit.path == REFRESH_PATH));
    assert!(!tokens.has_changed().unwrap());
    assert_eq!(tokens.borrow().as_deref(), Some("secret-token-1"));
    assert_eq!(
        rig.api.session(),
        Some(Session {
            token: "secret-token-1".to_string(),
            premium: false,
        })
    );

    rig.app.dispatch("auth.logout", Value::Null).await.unwrap();
    assert_eq!(next_token(&mut tokens).await, None);
    assert_eq!(*rig.auth.token().borrow(), None);
}

#[tokio::test]
async fn watch_starts_with_persisted_token_and_drops_stale_refresh_after_logout() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)])
        .on(REFRESH_PATH, [ok(r#"{"state":"connected"}"#).until(&gate)])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;

    let first = rig(dir.path(), &main, &star).await;
    first
        .app
        .dispatch("auth.set_session", json!({ "token": "saved" }))
        .await
        .unwrap();
    drop(first);

    let second = rig(dir.path(), &main, &star).await;
    let mut feed = second.app.feed(Scope::Main);
    let ServerMsg::Snapshot(snapshot) = feed.subscribe(vec![SLICE_KEY.to_string()]) else {
        panic!("expected snapshot");
    };
    assert!(!serde_json::to_string(&snapshot).unwrap().contains("saved"));
    let mut tokens = second.auth.token();
    assert_eq!(tokens.borrow().as_deref(), Some("saved"));

    let app = second.app.clone();
    let renew = tokio::spawn(async move { app.dispatch("auth.renew", Value::Null).await.unwrap() });
    wait_slice(&mut feed, &second.auth, |session| session.recovery.busy).await;

    second
        .app
        .dispatch("auth.logout", Value::Null)
        .await
        .unwrap();
    assert_eq!(next_token(&mut tokens).await, None);

    gate.open();
    renew.await.unwrap();
    assert_eq!(*tokens.borrow(), None);
    assert!(!tokens.has_changed().unwrap());
    assert_eq!(second.api.session(), None);
}
