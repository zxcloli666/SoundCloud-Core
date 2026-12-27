use crate::common;

use sc_auth::ACCOUNT_SLICE_KEY;
use sc_link::PROVIDER_KEY;
use serde_json::{Value, json};

use common::{ok, refused, rig_with};

const REQ_ID: &str = "prov-req-1";
const AUTH_URL: &str = "https://api.test/auth/providers/google?state=s1";

fn account_json(owner: &str, username: &str, providers: Value) -> String {
    json!({
        "ownerUserId": owner,
        "urn": format!("native:users:{owner}"),
        "isNative": true,
        "username": username,
        "handle": null,
        "avatarUrl": null,
        "bannerUrl": null,
        "scConnected": false,
        "scUserId": null,
        "scUsername": null,
        "hasMobileAccess": false,
        "providers": providers,
        "enabledProviders": ["google"]
    })
    .to_string()
}

#[tokio::test]
async fn resolve_provider_conflict_claims_provider_and_refreshes_account() {
    let rig = rig_with(None, Some("old-session")).await;
    rig.backend.on(
        "POST",
        "/auth/providers/google/start",
        [ok(
            &json!({ "url": AUTH_URL, "loginRequestId": REQ_ID }).to_string()
        )],
    );
    rig.backend.on(
        "GET",
        "/auth/providers/status",
        [ok(&json!({
            "status": "conflict",
            "conflict": {
                "provider": "google",
                "existingOwnerUserId": "owner-2",
                "existingUsername": "other",
                "existingAvatarUrl": null,
                "action": "claim_provider",
                "blockers": []
            }
        })
        .to_string())],
    );
    rig.backend.on(
        "POST",
        "/auth/providers/conflict/resolve",
        [ok(&json!({
            "resolved": true,
            "switchedSessionId": null,
            "username": "loli"
        })
        .to_string())],
    );
    rig.backend.on(
        "GET",
        "/me/account",
        [ok(&account_json(
            "owner-1",
            "loli",
            json!([{
                "provider": "google",
                "displayName": "Loli",
                "username": "loli@example.com",
                "linkedAt": "2026-12-27T00:00:00Z"
            }]),
        ))],
    );

    rig.call(
        "login.start_provider",
        json!({ "provider": "google", "mode": "link" }),
    )
    .await;
    let conflict = rig
        .until(PROVIDER_KEY, "conflict", |view| view["phase"] == "conflict")
        .await;
    assert_eq!(conflict["conflict"]["provider"], "google");
    assert_eq!(conflict["conflict"]["action"], "claim_provider");
    assert_eq!(conflict["conflict"]["blockers"], json!([]));

    let resolved = rig
        .call(
            "link.resolve_provider_conflict",
            json!({ "login_request_id": REQ_ID }),
        )
        .await;
    assert_eq!(resolved["resolved"], true);
    assert_eq!(resolved["switched_account"], false);
    assert_eq!(resolved["username"], "loli");

    let hits = rig.hits("POST", "/auth/providers/conflict/resolve");
    assert_eq!(hits.len(), 1);
    let sent: Value = serde_json::from_str(&hits[0].body).unwrap();
    assert_eq!(sent, json!({ "loginRequestId": REQ_ID }));

    assert_eq!(rig.auth.token().borrow().as_deref(), Some("old-session"));
    let account = rig.slice(ACCOUNT_SLICE_KEY);
    assert_eq!(account["loaded"], true);
    assert_eq!(account["owner_user_id"], "owner-1");
    assert_eq!(account["providers"][0]["provider"], "google");

    let provider = rig.slice(PROVIDER_KEY);
    assert_eq!(provider["phase"], "done");
    assert_eq!(provider["conflict"], Value::Null);
    assert_eq!(provider["merge"], Value::Null);
    assert_eq!(provider["error"], Value::Null);
}

#[tokio::test]
async fn resolve_provider_conflict_switches_session_when_server_returns_one() {
    let rig = rig_with(None, Some("old-session")).await;
    rig.backend.on(
        "POST",
        "/auth/providers/google/start",
        [ok(
            &json!({ "url": AUTH_URL, "loginRequestId": REQ_ID }).to_string()
        )],
    );
    rig.backend.on(
        "GET",
        "/auth/providers/status",
        [ok(&json!({
            "status": "conflict",
            "conflict": {
                "provider": "google",
                "existingOwnerUserId": "owner-2",
                "existingUsername": "existing_user",
                "existingAvatarUrl": "https://cdn.test/a.png",
                "action": "switch_to_existing",
                "blockers": ["existing_has_star"]
            }
        })
        .to_string())],
    );
    rig.backend.on(
        "POST",
        "/auth/providers/conflict/resolve",
        [ok(&json!({
            "resolved": true,
            "switchedSessionId": "new-session",
            "username": "existing_user"
        })
        .to_string())],
    );
    rig.backend.on(
        "GET",
        "/me/account",
        [ok(&account_json("owner-2", "existing_user", json!([])))],
    );

    rig.call(
        "login.start_provider",
        json!({ "provider": "google", "mode": "link" }),
    )
    .await;
    let conflict = rig
        .until(PROVIDER_KEY, "conflict", |view| view["phase"] == "conflict")
        .await;
    assert_eq!(conflict["conflict"]["action"], "switch_to_existing");
    assert_eq!(
        conflict["conflict"]["blockers"],
        json!(["existing_has_star"])
    );

    let resolved = rig
        .call(
            "link.resolve_provider_conflict",
            json!({ "login_request_id": REQ_ID }),
        )
        .await;
    assert_eq!(resolved["resolved"], true);
    assert_eq!(resolved["switched_account"], true);
    assert_eq!(resolved["username"], "existing_user");

    rig.until_token("switched", "new-session").await;
    let account_hits = rig.hits("GET", "/me/account");
    assert_eq!(account_hits.len(), 1);
    assert_eq!(account_hits[0].header("x-session-id"), Some("new-session"));
    let account = rig.slice(ACCOUNT_SLICE_KEY);
    assert_eq!(account["loaded"], true);
    assert_eq!(account["owner_user_id"], "owner-2");
    assert_eq!(account["username"], "existing_user");

    let provider = rig.slice(PROVIDER_KEY);
    assert_eq!(provider["phase"], "done");
    assert_eq!(provider["conflict"], Value::Null);
    assert_eq!(provider["merge"], Value::Null);
    assert_eq!(provider["error"], Value::Null);
}

#[tokio::test]
async fn resolve_provider_conflict_error_keeps_session_and_state() {
    let rig = rig_with(None, Some("old-session")).await;
    rig.backend.on(
        "POST",
        "/auth/providers/conflict/resolve",
        [refused(409, r#"{"error":"cannot_resolve"}"#)],
    );

    let failed = rig
        .app
        .dispatch(
            "link.resolve_provider_conflict",
            json!({ "login_request_id": REQ_ID }),
        )
        .await;
    assert!(failed.is_err());
    assert_eq!(rig.auth.token().borrow().as_deref(), Some("old-session"));
    assert_eq!(rig.hits("GET", "/me/account").len(), 0);
}
