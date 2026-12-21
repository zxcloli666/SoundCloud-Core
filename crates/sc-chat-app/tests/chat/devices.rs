use sc_chat::testkit::fixtures::device;
use sc_chat::testkit::{DEVICE, START_MS, Step};
use sc_notify::SoundKind;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Rig, Seed};

const OTHER: Uuid = Uuid::from_u128(0xde2);
const DAY_MS: i64 = 86_400_000;
const BORN: i64 = START_MS - 1_000;

fn list(unlocked: bool) -> Value {
    json!([
        device(DEVICE, START_MS - 10 * DAY_MS, true, true),
        device(OTHER, BORN, unlocked, false),
    ])
}

fn alerts(devices: &Value) -> usize {
    devices["alerts"].as_array().unwrap().len()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_device_alerts_reminds_and_is_confirmed_or_removed() {
    let rig = Rig::prepared(Seed::default(), false).await;
    let loads: Vec<_> = (0..3)
        .map(|_| rig.script("GET", "/chat/devices", Step::Json(200, list(false))))
        .collect();
    rig.go().await;
    let devices: Value = rig
        .until("chat.devices", "the alert", |devices: &Value| {
            alerts(devices) == 1
        })
        .await;
    assert_eq!(devices["alerts"][0]["id"], json!(OTHER));
    assert_eq!(devices["alerts"][0]["kind"], "added");
    assert_eq!(devices["list"].as_array().unwrap().len(), 2);

    rig.call(
        "chat.device_alerts_seen",
        json!({"id": OTHER, "later": true}),
    )
    .await;
    rig.until("chat.devices", "the alert waits", |devices: &Value| {
        alerts(devices) == 0
    })
    .await;
    let wait = BORN + DAY_MS - START_MS;
    rig.clock.pass("the reminder", wait as u64).await;
    rig.until("chat.devices", "the reminder", |devices: &Value| {
        alerts(devices) == 1
    })
    .await;

    for load in loads {
        rig.taken(load).await;
    }
    let confirm = format!("/chat/devices/{OTHER}/confirm");
    rig.server
        .on("POST", &confirm, Step::Empty(204, Vec::new()));
    rig.server.json("GET", "/chat/devices", list(true));
    rig.call("chat.device_confirm", json!({"id": OTHER})).await;
    let devices: Value = rig
        .until("chat.devices", "the confirmed device", |devices: &Value| {
            devices["list"][1]["history_unlocked"] == true
        })
        .await;
    assert_eq!(alerts(&devices), 0);

    let remove = format!("/chat/devices/{OTHER}");
    rig.server
        .on("DELETE", &remove, Step::Empty(204, Vec::new()));
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, START_MS - 10 * DAY_MS, true, true)]),
    );
    rig.call("chat.device_remove", json!({"id": OTHER})).await;
    rig.until("chat.devices", "the removed device", |devices: &Value| {
        devices["list"].as_array().unwrap().len() == 1
    })
    .await;
    assert_eq!(rig.server.calls_to("DELETE", &remove).len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_device_alerts_once_and_the_click_opens_settings() {
    let rig = Rig::prepared(Seed::default(), false).await;
    for _ in 0..3 {
        rig.server.json("GET", "/chat/devices", list(false));
    }
    rig.go().await;
    let alerts = rig.alerts.until("the device alert", 1).await;
    assert_eq!(alerts[0].id, format!("device:{OTHER}"));
    assert_eq!(alerts[0].title.as_deref(), Some("New device in chats"));
    assert_eq!(alerts[0].body, "Mac, macos. Was it you?");
    assert_eq!(alerts[0].sound, SoundKind::Default);

    rig.alerts.click(&alerts[0].id);
    rig.status("the click opens settings", |status| {
        status["nav"]["view"] == "settings"
    })
    .await;
    rig.call(
        "chat.device_alerts_seen",
        json!({"id": OTHER, "later": true}),
    )
    .await;
    let quiet: Value = serde_json::from_slice(
        &std::fs::read(rig.root().join("chat").join("devices.json")).unwrap(),
    )
    .unwrap();
    assert!(quiet["quiet"][OTHER.to_string()].as_i64().unwrap() > START_MS);
    assert_eq!(rig.alerts.seen().len(), 1);
}
