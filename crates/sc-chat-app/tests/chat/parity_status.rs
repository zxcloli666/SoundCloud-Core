use std::time::Duration;

use sc_chat::testkit::Step;
use serde_json::{Value, json};

use crate::support::{Rig, config};

const ZERO_SEED_B64: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_status_publishes_device_limit_and_clears_when_slot_frees() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    rig.server.json("GET", "/chat/config", config(true));
    rig.server.on(
        "POST",
        "/chat/devices",
        Step::Json(403, json!({"error": "chat_device_cap"})),
    );

    rig.sign_in().await;

    let limited = rig
        .status("device limit published", |s| !s["device_limit"].is_null())
        .await;
    assert_eq!(
        limited["device_limit"],
        json!({"kind": "cap", "devices_max": 10})
    );
    assert_eq!(limited["gate"], "limit");
    assert_eq!(limited["phase"], "starting");

    rig.script_ready();
    rig.clock.pass("limit floor", 2_000).await;
    let clock = rig.clock.clone();
    let stepper = tokio::spawn(async move {
        loop {
            clock.advance(60_000);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let ready = rig.phase("ready").await;
    stepper.abort();
    assert_eq!(ready["device_limit"], Value::Null);
    assert_eq!(ready["gate"], "open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_status_publishes_checking_while_solving_auth_pow() {
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    rig.server.on(
        "GET",
        "/auth/login",
        Step::Json(
            429,
            json!({
                "error": "chat_pow_required",
                "v": 1,
                "seed": ZERO_SEED_B64,
                "effort": u32::MAX,
            }),
        ),
    );

    rig.call("chat.login_begin", Value::Null).await;
    rig.clock.napping("checking delay", 1_000).await;
    assert_eq!(
        rig.slice::<Value>("chat.status").unwrap()["checking"],
        false
    );

    rig.clock.pass("checking delay", 1_000).await;
    rig.status("checking becomes true", |s| s["checking"] == true)
        .await;

    rig.call("chat.login_cancel", Value::Null).await;
    rig.status("checking clears on cancel", |s| s["checking"] == false)
        .await;
}
