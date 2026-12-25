use crate::common;

use serde_json::{Value, json};

use common::{TOKEN, drain, ok, refused, rig, rig_with};

fn claimed(session: &str, mode: &str) -> sc_api::testing::Reply {
    ok(&json!({ "sessionId": session, "mode": mode }).to_string())
}

fn qr(mode: &str) -> String {
    format!("scd://link?token={TOKEN}&mode={mode}")
}

#[tokio::test]
async fn approving_a_pull_code_shows_the_account_and_claims_with_the_session() {
    let rig = rig_with(None, Some("mine")).await;
    rig.until_profile().await;
    rig.backend.on(
        "POST",
        "/auth/link/claim",
        [claimed("other-device", "pull")],
    );
    rig.call("link.approve_scan", json!({ "text": qr("pull") }))
        .await;
    let ready = rig.slice("link.approve");
    assert_eq!(ready["status"], "ready");
    assert_eq!(ready["mode"], "pull");
    assert_eq!(ready["account"], "loli");
    assert_eq!(ready["replaces"], false);
    assert_eq!(rig.hits("POST", "/auth/link/claim").len(), 0);

    rig.call("link.approve_confirm", Value::Null).await;
    assert_eq!(rig.slice("link.approve")["status"], "done");
    let claim = &rig.hits("POST", "/auth/link/claim")[0];
    assert_eq!(claim.header("x-session-id"), Some("mine"));
    assert!(claim.body.contains(TOKEN));
    assert_eq!(rig.auth.token().borrow().as_deref(), Some("mine"));

    rig.call("link.approve_confirm", Value::Null).await;
    assert_eq!(rig.hits("POST", "/auth/link/claim").len(), 1);
}

#[tokio::test]
async fn approving_a_push_code_signs_this_device_in_and_warns_about_replacing() {
    let rig = rig().await;
    rig.backend
        .on("POST", "/auth/link/claim", [claimed("pushed-in", "push")]);
    rig.call("link.approve_scan", json!({ "text": qr("push") }))
        .await;
    let ready = rig.slice("link.approve");
    assert_eq!(ready["status"], "ready");
    assert_eq!(ready["replaces"], false);
    rig.call("link.approve_confirm", Value::Null).await;
    assert_eq!(rig.slice("link.approve")["status"], "done");
    assert_eq!(
        rig.hits("POST", "/auth/link/claim")[0].header("x-session-id"),
        None
    );
    rig.until_token("kept", "pushed-in").await;

    rig.call("link.approve_scan", json!({ "text": qr("push") }))
        .await;
    assert_eq!(rig.slice("link.approve")["replaces"], true);
    rig.call("link.approve_cancel", Value::Null).await;
    assert_eq!(rig.slice("link.approve")["status"], "idle");
}

#[tokio::test]
async fn approve_errors_are_told_apart() {
    let rig = rig_with(None, Some("mine")).await;
    let cases = [
        (refused(404, "{}"), "invalid", Value::Null),
        (refused(400, "{}"), "expired", Value::Null),
        (refused(401, "{}"), "reauth", Value::Null),
        (
            refused(429, "{}").header("retry-after", "9"),
            "limited",
            json!(9),
        ),
        (refused(502, "down"), "unreachable", Value::Null),
        (refused(418, "{}"), "failed", Value::Null),
    ];
    for (reply, kind, retry) in cases {
        rig.backend.on("POST", "/auth/link/claim", [reply]);
        rig.call("link.approve_scan", json!({ "text": qr("pull") }))
            .await;
        rig.call("link.approve_confirm", Value::Null).await;
        let view = rig.slice("link.approve");
        assert_eq!(view["status"], "failed");
        assert_eq!(view["error"]["kind"], kind);
        assert_eq!(view["error"]["retry_after_s"], retry);
    }

    rig.call(
        "link.approve_scan",
        json!({ "text": "scd://link?token=short&mode=pull" }),
    )
    .await;
    assert_eq!(rig.slice("link.approve")["error"]["kind"], "invalid");
    rig.call("link.approve_scan", json!({ "text": "hello" }))
        .await;
    assert_eq!(rig.slice("link.approve")["error"]["kind"], "invalid");
}

#[tokio::test]
async fn a_pull_code_cannot_be_approved_while_signed_out() {
    let rig = rig().await;
    rig.call("link.approve_scan", json!({ "text": qr("pull") }))
        .await;
    let view = rig.slice("link.approve");
    assert_eq!(view["status"], "failed");
    assert_eq!(view["error"]["kind"], "sign_in_required");
}

#[tokio::test]
async fn incoming_links_become_one_open_event_and_repeats_are_dropped() {
    let rig = rig().await;
    let mut events = rig.events();

    let shown = rig
        .call(
            "link.incoming",
            json!({ "text": "https://soundcloud.com/a/b?x=1" }),
        )
        .await;
    assert_eq!(
        shown,
        json!({ "kind": "resolve", "url": "https://soundcloud.com/a/b?x=1" })
    );
    let again = rig
        .call(
            "link.incoming",
            json!({ "text": "https://soundcloud.com/a/b?x=1" }),
        )
        .await;
    assert_eq!(again, Value::Null);
    rig.call(
        "link.incoming",
        json!({ "text": format!("scd://invite?token={TOKEN}") }),
    )
    .await;
    rig.call(
        "link.incoming",
        json!({ "text": "sc://auth?code=c&state=s" }),
    )
    .await;
    let seen = drain(&mut events, "link.open");
    assert_eq!(
        seen,
        [
            json!({ "kind": "resolve", "url": "https://soundcloud.com/a/b?x=1" }),
            json!({ "kind": "invite", "token": TOKEN }),
            json!({ "kind": "auth", "code": "c", "state": "s" }),
        ]
    );

    let first = rig.call("link.take_pending", Value::Null).await;
    assert_eq!(first["kind"], "invite");
    assert_eq!(
        rig.call("link.take_pending", Value::Null).await,
        Value::Null
    );
}

#[tokio::test]
async fn a_scanned_qr_link_stages_the_approval_and_bad_links_are_errors() {
    let rig = rig_with(None, Some("mine")).await;
    let mut events = rig.events();
    rig.call("link.incoming", json!({ "text": qr("pull") }))
        .await;
    assert_eq!(rig.slice("link.approve")["status"], "ready");
    assert_eq!(drain(&mut events, "link.open").len(), 1);

    for bad in [
        "https://example.com/x",
        "ftp://x",
        "sc://nothing",
        "sc://auth?code=c",
    ] {
        let error = rig
            .app
            .dispatch("link.incoming", json!({ "text": bad }))
            .await
            .unwrap_err();
        assert_eq!(error.code, "invalid_link", "{bad}");
    }
    assert_eq!(drain(&mut events, "link.open").len(), 0);
}

#[tokio::test]
async fn pending_links_expire_with_the_held_clock() {
    let rig = rig().await;
    rig.call(
        "link.incoming",
        json!({ "text": "https://soundcloud.com/old" }),
    )
    .await;
    rig.clock.advance(15 * 60_000 + 1);
    assert_eq!(
        rig.call("link.take_pending", Value::Null).await,
        Value::Null
    );
}

#[tokio::test]
async fn incoming_partner_ref_links_dedup_and_queue_as_open_events() {
    let rig = rig().await;
    let mut events = rig.events();

    let first = rig
        .call("link.incoming", json!({ "text": "sc://ref/vanya" }))
        .await;
    assert_eq!(
        first,
        json!({ "kind": "ref", "slug": "vanya", "choice": null })
    );

    let dup = rig
        .call(
            "link.incoming",
            json!({ "text": "sc://ref/VANYA/?bonus=weird" }),
        )
        .await;
    assert_eq!(dup, Value::Null);

    let with_choice = rig
        .call(
            "link.incoming",
            json!({ "text": "sc://ref/VANYA/?bonus=discount" }),
        )
        .await;
    assert_eq!(
        with_choice,
        json!({ "kind": "ref", "slug": "vanya", "choice": "discount" })
    );

    let dup_choice = rig
        .call(
            "link.incoming",
            json!({ "text": "sc://ref/vanya?bonus=discount" }),
        )
        .await;
    assert_eq!(dup_choice, Value::Null);

    let seen = drain(&mut events, "link.open");
    assert_eq!(
        seen,
        [
            json!({ "kind": "ref", "slug": "vanya", "choice": null }),
            json!({ "kind": "ref", "slug": "vanya", "choice": "discount" }),
        ]
    );

    let pending = rig.call("link.take_pending", Value::Null).await;
    assert_eq!(
        pending,
        json!({ "kind": "ref", "slug": "vanya", "choice": "discount" })
    );
    assert_eq!(
        rig.call("link.take_pending", Value::Null).await,
        Value::Null
    );

    let bad = rig
        .app
        .dispatch("link.incoming", json!({ "text": "sc://ref/ab" }))
        .await
        .unwrap_err();
    assert_eq!(bad.code, "invalid_link");
}
