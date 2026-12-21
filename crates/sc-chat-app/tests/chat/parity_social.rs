use sc_chat::testkit::fixtures::{card, device};
use sc_chat::testkit::{DEVICE, PEER, START_MS, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Rig, Seed};

const OTHER: Uuid = Uuid::from_u128(0xde9);
const DAY_MS: i64 = 86_400_000;
const BORN: i64 = START_MS - 1_000;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_user_card_returns_card_and_publishes_user_slice() {
    let rig = Rig::seeded(Seed::default()).await;
    let path = format!("/chat/users/{PEER}/card");
    let mut payload = card(PEER, "Daft Peer");
    payload["can_message"] = json!("request");
    payload["contact"] = json!(true);
    rig.server.json("GET", &path, payload);

    let returned = rig.call("chat.user_card", json!({"user_id": PEER})).await;

    assert_eq!(rig.server.calls_to("GET", &path).len(), 1);
    assert_eq!(returned["user"]["id"], PEER);
    assert_eq!(returned["user"]["name"], "Daft Peer");
    assert_eq!(returned["can_message"], true);
    assert_eq!(returned["contact"], true);
    assert_eq!(returned["blocked"], false);
    let user: Value = rig
        .until(
            &format!("chat_user:{PEER}"),
            "the user slice from card",
            |u: &Value| u["name"] == "Daft Peer" && u["mutual"] == true,
        )
        .await;
    assert_eq!(user["id"], PEER);
    assert_eq!(user["blocked"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_device_not_me_revokes_device_clears_alert_and_refreshes_devices() {
    let rig = Rig::prepared(Seed::default(), false).await;
    let two = json!([
        device(DEVICE, START_MS - 10 * DAY_MS, true, true),
        device(OTHER, BORN, false, false),
    ]);
    let loads: Vec<_> = (0..3)
        .map(|_| rig.script("GET", "/chat/devices", Step::Json(200, two.clone())))
        .collect();
    rig.go().await;
    let initial: Value = rig
        .until(
            "chat.devices",
            "the unrecognized device alert",
            |d: &Value| d["alerts"].as_array().unwrap().len() == 1,
        )
        .await;
    assert_eq!(initial["alerts"][0]["id"], json!(OTHER));
    assert_eq!(initial["list"].as_array().unwrap().len(), 2);
    for load in loads {
        rig.taken(load).await;
    }

    let not_me = format!("/chat/devices/{OTHER}/not-me");
    rig.server.on("POST", &not_me, Step::Empty(204, Vec::new()));
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, START_MS - 10 * DAY_MS, true, true)]),
    );

    rig.call("chat.device_not_me", json!({"id": OTHER})).await;

    let refreshed: Value = rig
        .until(
            "chat.devices",
            "device revoked after not-me",
            |d: &Value| {
                d["alerts"].as_array().unwrap().is_empty()
                    && d["list"].as_array().unwrap().len() == 1
            },
        )
        .await;
    assert_eq!(refreshed["list"][0]["id"], json!(DEVICE));
    assert_eq!(rig.server.calls_to("POST", &not_me).len(), 1);
}
