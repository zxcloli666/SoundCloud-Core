use crate::common;

use serde_json::{Value, json};

use common::{Rig, drain, ok, refused, rig, rig_with};

const ID: &str = "5d2c0000-0000-4000-8000-000000000003";
const URL: &str = "https://phone.test/connect?state=abc";

fn started() -> sc_api::testing::Reply {
    ok(&json!({
        "id": ID,
        "url": URL,
        "account": { "username": "loli", "avatarUrl": "https://img.test/a.png" },
    })
    .to_string())
}

fn remote(status: &str) -> sc_api::testing::Reply {
    ok(&json!({ "status": status }).to_string())
}

async fn open(rig: &Rig) -> Value {
    rig.backend.on("POST", "/auth/mobile/link", [started()]);
    rig.call("link.phone_open", Value::Null).await;
    rig.until("link.phone", "waiting", |view| view["phase"] == "waiting")
        .await
}

async fn waiting_for_hits(rig: &Rig, method: &str, path: &str, count: usize) {
    let mut spins = 0;
    while rig.hits(method, path).len() < count {
        tokio::task::yield_now().await;
        spins += 1;
        assert!(spins < 200_000, "{method} {path} never came");
    }
}

#[tokio::test]
async fn the_link_starts_in_the_browser_and_the_status_walks_to_completed() {
    let rig = rig_with(None, Some("mine")).await;
    let mut events = rig.events();
    rig.backend.on(
        "GET",
        "/auth/mobile/link/status",
        [remote("pending"), remote("processing"), remote("completed")],
    );
    rig.backend.on(
        "GET",
        "/me/mobile",
        [ok(r#"{"available":true,"linked":true,"status":"active","plan":"high_tier","uqOptIn":false}"#)],
    );

    let shown = open(&rig).await;
    assert_eq!(shown["active"], true);
    assert_eq!(shown["dialog_open"], true);
    assert_eq!(shown["account"]["username"], "loli");
    assert_eq!(shown["account"]["avatar_url"], "https://img.test/a.png");
    assert_eq!(shown["minutes"], 15);
    assert_eq!(shown["can_reopen"], true);
    assert_eq!(rig.opened(), [URL]);
    assert_eq!(
        rig.hits("POST", "/auth/mobile/link")[0].header("x-session-id"),
        Some("mine")
    );

    rig.fire().await;
    rig.fire().await;
    let received = rig
        .until("link.phone", "received", |view| view["phase"] == "received")
        .await;
    assert_eq!(received["step"], 1);
    rig.fire().await;
    let done = rig
        .until("link.phone", "completed", |view| {
            view["phase"] == "completed"
        })
        .await;
    assert_eq!(done["step"], 2);
    assert_eq!(
        rig.hits("GET", "/auth/mobile/link/status")[0].path,
        format!("/auth/mobile/link/status?id={ID}")
    );
    rig.until("link.mobile", "linked", |view| view["linked"] == true)
        .await;
    assert_eq!(rig.slice("link.mobile")["uq"], "allowed");
    assert_eq!(
        drain(&mut events, "link.phone_done"),
        [json!({ "phase": "completed", "dialog_open": true })]
    );

    rig.call("link.phone_close", Value::Null).await;
    assert_eq!(rig.slice("link.phone")["active"], false);
}

#[tokio::test]
async fn a_closed_dialog_dismisses_a_finished_flow_by_itself() {
    let rig = rig().await;
    rig.backend.on(
        "GET",
        "/auth/mobile/link/status",
        [remote("account_mismatch")],
    );
    open(&rig).await;
    rig.call("link.phone_close", Value::Null).await;
    assert_eq!(rig.slice("link.phone")["active"], true);
    rig.fire().await;
    let gone = rig
        .until("link.phone", "dismissed", |view| view["active"] == false)
        .await;
    assert_eq!(gone["phase"], "starting");
}

#[tokio::test]
async fn each_final_status_ends_the_flow_while_the_dialog_is_open() {
    let rig = rig().await;
    for (status, phase) in [
        ("account_mismatch", "mismatch"),
        ("failed", "failed"),
        ("expired", "expired"),
    ] {
        rig.backend
            .on("GET", "/auth/mobile/link/status", [remote(status)]);
        open(&rig).await;
        rig.fire().await;
        rig.until("link.phone", phase, |view| view["phase"] == phase)
            .await;
        rig.call("link.phone_close", Value::Null).await;
    }
}

#[tokio::test]
async fn the_ttl_and_a_refused_start_end_the_flow() {
    let rig = rig().await;
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);
    open(&rig).await;
    rig.jump(15 * 60_000 + 1).await;
    rig.until("link.phone", "ttl", |view| view["phase"] == "expired")
        .await;
    rig.call("link.phone_close", Value::Null).await;

    rig.backend
        .on("POST", "/auth/mobile/link", [refused(500, "no")]);
    rig.call("link.phone_open", Value::Null).await;
    rig.until("link.phone", "failed", |view| view["phase"] == "failed")
        .await;
}

#[tokio::test]
async fn pasting_a_callback_submits_it_and_a_bad_paste_is_flagged() {
    let rig = rig().await;
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);
    rig.backend
        .on("POST", "/auth/mobile/link/callback", [ok("{}")]);
    open(&rig).await;

    rig.call("link.phone_paste", json!({ "text": "not a link" }))
        .await;
    assert_eq!(rig.slice("link.phone")["paste_invalid"], true);
    rig.call("link.phone_clear_paste_error", Value::Null).await;
    assert_eq!(rig.slice("link.phone")["paste_invalid"], false);

    rig.call(
        "link.phone_paste",
        json!({ "text": "sc://auth?code=the-code&state=the-state" }),
    )
    .await;
    let received = rig.slice("link.phone");
    assert_eq!(received["phase"], "received");
    assert_eq!(received["paste_invalid"], false);
    let body: Value =
        serde_json::from_str(&rig.hits("POST", "/auth/mobile/link/callback")[0].body).unwrap();
    assert_eq!(
        body,
        json!({ "id": ID, "code": "the-code", "state": "the-state" })
    );

    rig.call(
        "link.phone_paste",
        json!({ "text": "sc://auth?code=the-code&state=the-state" }),
    )
    .await;
    assert_eq!(rig.hits("POST", "/auth/mobile/link/callback").len(), 1);
}

#[tokio::test]
async fn a_link_that_arrives_while_waiting_goes_to_the_flow_and_not_to_the_ui() {
    let rig = rig().await;
    let mut events = rig.events();
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);
    rig.backend.on(
        "POST",
        "/auth/mobile/link/callback",
        [
            refused(503, r#"{"code":"mobile_link_not_replicated"}"#),
            refused(429, r#"{"code":"mobile_rate_limited"}"#).header("retry-after", "4"),
            ok("{}"),
        ],
    );
    open(&rig).await;
    rig.call(
        "link.incoming",
        json!({ "text": "sc://auth?code=c1&state=s1" }),
    )
    .await;
    rig.until("link.phone", "received", |view| view["phase"] == "received")
        .await;
    waiting_for_hits(&rig, "POST", "/auth/mobile/link/callback", 1).await;
    let before = rig.clock.now();
    for count in [2, 3] {
        while rig.hits("POST", "/auth/mobile/link/callback").len() < count {
            rig.fire().await;
            tokio::task::yield_now().await;
        }
    }
    assert!(rig.clock.now() - before >= 6_000);
    assert_eq!(rig.slice("link.phone")["phase"], "received");
    assert_eq!(drain(&mut events, "link.open").len(), 0);
}

#[tokio::test]
async fn a_refused_callback_ends_the_flow_by_its_code() {
    let rig = rig().await;
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);
    for (reply, phase) in [
        (refused(410, r#"{"code":"mobile_link_expired"}"#), "expired"),
        (refused(400, r#"{"code":"mobile_bad"}"#), "failed"),
    ] {
        rig.backend
            .on("POST", "/auth/mobile/link/callback", [reply]);
        open(&rig).await;
        rig.call(
            "link.phone_paste",
            json!({ "text": "sc://auth?code=c&state=s-".to_owned() + phase }),
        )
        .await;
        rig.until("link.phone", phase, |view| view["phase"] == phase)
            .await;
        rig.call("link.phone_close", Value::Null).await;
    }
}

#[tokio::test]
async fn the_pending_poll_does_not_write_the_slice_before_the_minute_changes() {
    let rig = rig().await;
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);
    open(&rig).await;
    rig.fire().await;
    waiting_for_hits(&rig, "GET", "/auth/mobile/link/status", 1).await;
    let version = rig.version("link.phone");
    rig.fire().await;
    waiting_for_hits(&rig, "GET", "/auth/mobile/link/status", 2).await;
    rig.fire().await;
    waiting_for_hits(&rig, "GET", "/auth/mobile/link/status", 3).await;
    assert_eq!(rig.version("link.phone"), version);
}

#[tokio::test]
async fn legacy_mobile_link_imports_once_and_resumes_the_flow() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let legacy = data.join("sc-mobile-link.json");
    std::fs::write(
        &legacy,
        json!({ "id": ID, "startedAt": common::NOW - 60_000 }).to_string(),
    )
    .unwrap();

    let clock = sc_link::testing::HeldClock::new(common::NOW);
    let rig = common::start(dir, None, clock).await;
    rig.backend
        .on("GET", "/auth/mobile/link/status", [remote("pending")]);

    let shown = rig
        .until("link.phone", "resumed from legacy", |view| {
            view["active"] == true && view["phase"] == "waiting"
        })
        .await;
    assert_eq!(shown["minutes"], 14);
    rig.fire().await;
    waiting_for_hits(&rig, "GET", "/auth/mobile/link/status", 1).await;
    assert_eq!(
        rig.hits("GET", "/auth/mobile/link/status")[0].path,
        format!("/auth/mobile/link/status?id={ID}")
    );

    let state_file = rig.dir.path().join("state").join("phone_link.json");
    for _ in 0..200 {
        if std::fs::read_to_string(&state_file).is_ok_and(|text| text.contains(ID)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(state_file.exists());

    std::fs::write(&state_file, r#"{"version":1,"value":{"flow":null}}"#).unwrap();
    std::fs::write(
        &legacy,
        json!({ "id": "other-flow", "startedAt": common::NOW }).to_string(),
    )
    .unwrap();
    let again_clock = sc_link::testing::HeldClock::new(common::NOW);
    let rig_again = common::start(rig.dir, None, again_clock).await;
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    assert_eq!(rig_again.slice("link.phone")["active"], false);
}
