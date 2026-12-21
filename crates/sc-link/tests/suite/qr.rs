use crate::common;

use std::sync::Arc;

use sc_chat::{ChatError, LinkCreated, LinkMode, LinkPoll, LinkState};
use serde_json::{Value, json};

use common::{FakeSealed, NOW, Rig, TOKEN, iso, ok, refused, rig, rig_with};

const ID: &str = "7c1f0000-0000-4000-8000-000000000002";

fn created(token: &str, ttl_ms: u64) -> sc_api::testing::Reply {
    ok(&json!({
        "linkRequestId": ID,
        "claimToken": token,
        "expiresAt": iso(NOW + ttl_ms),
    })
    .to_string())
}

fn link_status(body: Value) -> sc_api::testing::Reply {
    ok(&body.to_string())
}

async fn pending(rig: &Rig) -> Value {
    rig.until("link.qr", "pending", |view| view["status"] == "pending")
        .await
}

#[tokio::test]
async fn a_pull_code_is_shown_with_its_matrix_and_the_session_arrives_by_polling() {
    let rig = rig().await;
    rig.backend
        .on("POST", "/auth/link/create", [created(TOKEN, 300_000)]);
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [
            link_status(json!({ "status": "pending", "mode": "pull" })),
            link_status(json!({ "status": "claimed", "mode": "pull", "sessionId": "pulled-1" })),
        ],
    );

    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    let shown = pending(&rig).await;
    assert_eq!(shown["mode"], "pull");
    assert_eq!(
        shown["payload"],
        format!("scd://link?token={TOKEN}&mode=pull")
    );
    assert_eq!(shown["expires_at"], NOW + 300_000);
    let size = shown["matrix"]["size"].as_u64().unwrap();
    assert!(size >= 21);
    assert_eq!(
        shown["matrix"]["dark"].as_str().unwrap().len() as u64,
        size * size
    );
    let create = &rig.hits("POST", "/auth/link/create")[0];
    assert_eq!(create.header("x-session-id"), None);
    assert!(create.body.contains("\"pull\""));

    rig.fire().await;
    rig.fire().await;
    rig.until("link.qr", "claimed", |view| view["status"] == "claimed")
        .await;
    rig.until_token("kept", "pulled-1").await;
    assert_eq!(
        rig.hits("GET", "/auth/link/status")[0].path,
        format!("/auth/link/status?id={ID}")
    );
    assert_eq!(rig.clock.now(), NOW + 4_000);
}

#[tokio::test]
async fn a_push_code_needs_the_session_and_ends_without_touching_it() {
    let rig = rig_with(None, Some("pusher")).await;
    rig.backend
        .on("POST", "/auth/link/create", [created(TOKEN, 300_000)]);
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [link_status(json!({ "status": "claimed", "mode": "push" }))],
    );
    rig.call("link.qr_start", json!({ "mode": "push" })).await;
    let shown = pending(&rig).await;
    assert_eq!(
        shown["payload"],
        format!("scd://link?token={TOKEN}&mode=push")
    );
    assert_eq!(
        rig.hits("POST", "/auth/link/create")[0].header("x-session-id"),
        Some("pusher")
    );
    rig.fire().await;
    rig.until("link.qr", "claimed", |view| view["status"] == "claimed")
        .await;
    assert_eq!(rig.auth.token().borrow().as_deref(), Some("pusher"));
}

#[tokio::test]
async fn the_code_is_renewed_when_the_server_or_the_local_clock_says_it_ran_out() {
    let rig = rig().await;
    rig.backend.on(
        "POST",
        "/auth/link/create",
        [
            created("first-token-0123456789", 300_000),
            created("second-token-012345678", 300_000),
        ],
    );
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [link_status(json!({ "status": "expired", "mode": "pull" }))],
    );
    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    pending(&rig).await;
    rig.fire().await;
    let second = rig
        .until("link.qr", "second code", |view| {
            view["payload"]
                .as_str()
                .is_some_and(|p| p.contains("second-token"))
        })
        .await;
    assert_eq!(second["status"], "pending");
    assert_eq!(rig.hits("POST", "/auth/link/create").len(), 2);

    rig.backend.on(
        "POST",
        "/auth/link/create",
        [created("third-token-0123456789", 300_000)],
    );
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [link_status(json!({ "status": "pending", "mode": "pull" }))],
    );
    rig.jump(301_000).await;
    rig.until("link.qr", "third code", |view| {
        view["payload"]
            .as_str()
            .is_some_and(|p| p.contains("third-token"))
    })
    .await;
}

#[tokio::test]
async fn failures_have_their_own_kind_and_stop_clears_the_code() {
    let rig = rig().await;
    let cases = [
        (
            "pull",
            refused(429, "{}").header("retry-after", "12"),
            "limited",
            json!(12),
        ),
        ("pull", refused(502, "down"), "unreachable", Value::Null),
        (
            "pull",
            refused(400, r#"{"message":"odd"}"#),
            "failed",
            Value::Null,
        ),
        ("push", refused(401, "{}"), "sign_in_required", Value::Null),
    ];
    for (mode, reply, kind, retry) in cases {
        rig.backend.on("POST", "/auth/link/create", [reply]);
        rig.call("link.qr_start", json!({ "mode": mode })).await;
        let failed = rig
            .until("link.qr", "failed", |view| view["status"] == "failed")
            .await;
        assert_eq!(failed["error"]["kind"], kind);
        assert_eq!(failed["error"]["retry_after_s"], retry);
        assert_eq!(failed["payload"], Value::Null);
    }

    rig.backend
        .on("POST", "/auth/link/create", [created(TOKEN, 300_000)]);
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [link_status(
            json!({ "status": "failed", "mode": "pull", "error": "nope" }),
        )],
    );
    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    pending(&rig).await;
    rig.fire().await;
    let failed = rig
        .until("link.qr", "server failed", |view| {
            view["status"] == "failed"
        })
        .await;
    assert_eq!(failed["error"]["kind"], "failed");

    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    pending(&rig).await;
    rig.call("link.qr_stop", Value::Null).await;
    let idle = rig.slice("link.qr");
    assert_eq!(idle["status"], "idle");
    assert_eq!(idle["payload"], Value::Null);
}

#[tokio::test]
async fn polling_a_pending_code_does_not_write_the_slice() {
    let rig = rig().await;
    rig.backend
        .on("POST", "/auth/link/create", [created(TOKEN, 300_000)]);
    rig.backend.on(
        "GET",
        "/auth/link/status",
        [link_status(json!({ "status": "pending", "mode": "pull" }))],
    );
    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    pending(&rig).await;
    let version = rig.version("link.qr");
    for round in 1..=3 {
        rig.fire().await;
        let mut spins = 0;
        while rig.hits("GET", "/auth/link/status").len() < round {
            tokio::task::yield_now().await;
            spins += 1;
            assert!(spins < 100_000, "the poll never came");
        }
    }
    assert_eq!(rig.version("link.qr"), version);
}

fn sealed_created(token: &str) -> LinkCreated {
    LinkCreated {
        link_request_id: ID.into(),
        claim_token: token.into(),
        expires_at: (NOW + 300_000) as i64,
        mode: LinkMode::Pull,
    }
}

#[tokio::test]
async fn the_sealed_channel_makes_the_code_and_a_keychain_refusal_is_shown() {
    let sealed = Arc::new(FakeSealed::default());
    let rig = rig_with(Some(sealed.clone()), None).await;
    *sealed.creates.lock().unwrap() = [Err(ChatError::KeychainDenied)].into();
    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    let shown = rig
        .until("link.qr", "keychain", |view| view["status"] == "keychain")
        .await;
    assert_eq!(shown["keychain"], "denied");

    *sealed.creates.lock().unwrap() = [Ok(sealed_created(TOKEN))].into();
    *sealed.link_polls.lock().unwrap() = [Ok(LinkPoll {
        status: LinkState::Claimed,
        mode: LinkMode::Pull,
        session_id: Some("sealed-pulled".into()),
        error: None,
    })]
    .into();
    rig.call("link.qr_start", json!({ "mode": "pull" })).await;
    pending(&rig).await;
    rig.fire().await;
    rig.until("link.qr", "claimed", |view| view["status"] == "claimed")
        .await;
    rig.until_token("kept", "sealed-pulled").await;
    assert_eq!(rig.hits("POST", "/auth/link/create").len(), 0);

    rig.call("link.qr_start", json!({ "mode": "pull", "plain": true }))
        .await;
    rig.until("link.qr", "plain code", |view| view["status"] == "failed")
        .await;
    assert_eq!(rig.hits("POST", "/auth/link/create").len(), 1);
}
