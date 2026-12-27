use crate::common;

use sc_auth::{ACCOUNT_SLICE_KEY, AuthChange};
use serde_json::{Value, json};

use common::{Script, USER, drain, ok, quiet_for, rig, settle, status};

fn account_body() -> String {
    json!({
        "ownerUserId": "owner-7",
        "urn": "soundcloud:users:7",
        "isNative": true,
        "username": "loli",
        "handle": "loli",
        "avatarUrl": null,
        "bannerUrl": null,
        "scConnected": false,
        "scUserId": null,
        "scUsername": null,
        "hasMobileAccess": false,
        "providers": [],
        "enabledProviders": ["google"]
    })
    .to_string()
}

#[tokio::test]
async fn deleting_account_clears_local_session_without_calling_logout() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":true}"#)])
        .on(
            "/me/account",
            [ok(&account_body()), ok(r#"{"deleted":true}"#)],
        );
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("doomed").await.unwrap();
    settle(&rig.auth, |session| session.validated && session.premium).await;
    rig.app
        .dispatch("auth.account_refresh", Value::Null)
        .await
        .unwrap();
    let before = rig.app.store().get(ACCOUNT_SLICE_KEY).unwrap();
    assert_eq!(before.value["loaded"], true);
    let mut changes = rig.auth.subscribe();

    rig.app
        .dispatch("auth.delete_account", Value::Null)
        .await
        .unwrap();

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

    let after = rig.app.store().get(ACCOUNT_SLICE_KEY).unwrap();
    assert_eq!(after.value["loaded"], false);
    assert_eq!(after.value["owner_user_id"], "");

    quiet_for(100).await;
    let all_hits: Vec<_> = main
        .hits()
        .into_iter()
        .chain(star.hits().into_iter())
        .collect();
    let delete_hit = all_hits
        .iter()
        .find(|hit| hit.method == "DELETE" && hit.path == "/me/account")
        .expect("DELETE /me/account was not called");
    assert_eq!(delete_hit.header("x-session-id"), Some("doomed"));
    assert!(
        !all_hits.iter().any(|hit| hit.path == "/auth/logout"),
        "delete_account must not call /auth/logout"
    );

    let saved = std::fs::read_to_string(dir.path().join("state").join("auth.json")).unwrap();
    assert!(!saved.contains("doomed"));
}

#[tokio::test]
async fn failed_delete_account_keeps_the_local_session() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)])
        .on("/me/account", [status(409)]);
    let main = script.serve().await;
    let star = script.serve().await;
    let rig = rig(dir.path(), &main, &star).await;

    rig.auth.set_session("kept").await.unwrap();
    settle(&rig.auth, |session| session.validated).await;

    let failed = rig.app.dispatch("auth.delete_account", Value::Null).await;
    assert!(failed.is_err());
    assert!(rig.auth.logged_in());
    assert_eq!(rig.api.session().map(|s| s.token), Some("kept".to_string()));
}
