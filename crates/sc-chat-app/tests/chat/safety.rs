use sc_chat::testkit::{PEER, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::send::write;
use crate::support::{Rig, id, peer_seed};

async fn started(answer: Value) -> Rig {
    let rig = Rig::prepared(peer_seed(), false).await;
    rig.server.json("GET", "/chat/settings", answer);
    rig.go().await;
    rig.until("chat.settings", "the settings", |found: &Value| {
        !found.is_null()
    })
    .await;
    rig
}

fn settings(typing: bool) -> Value {
    json!({
        "dm_policy": "everyone",
        "read_receipts": true,
        "typing": typing,
        "presence_share": true,
        "restricted_until": null,
        "restriction_scope": [],
        "blocked": [],
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_load_once_and_round_trip_through_the_server() {
    let rig = started(settings(true)).await;
    rig.deliver(2, Vec::new()).await;
    assert_eq!(rig.server.calls_to("GET", "/chat/settings").len(), 1);
    let loaded: Value = rig.slice("chat.settings").unwrap();
    assert_eq!(loaded["typing"], true);
    assert_eq!(loaded["dm_policy"], "everyone");

    rig.server.json("PUT", "/chat/settings", settings(false));
    let saved = rig
        .call("chat.settings_put", json!({"patch": {"typing": false}}))
        .await;
    assert_eq!(saved["typing"], false);
    rig.until("chat.settings", "typing off", |found: &Value| {
        found["typing"] == false
    })
    .await;
    let puts = rig.server.calls_to("PUT", "/chat/settings");
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].body, json!({"typing": false}));
    rig.deliver(3, Vec::new()).await;
    assert_eq!(rig.server.calls_to("GET", "/chat/settings").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_and_report_reach_the_thread() {
    let rig = started(settings(true)).await;
    rig.posted(3).await;
    let conv = id(1);
    rig.open(conv).await;
    write(&rig, conv, "hi").await;
    rig.compose_until(conv, "a sendable text", |c| c["can_send"] == true)
        .await;

    let blocks = format!("/chat/blocks/{PEER}");
    rig.server.on("PUT", &blocks, Step::Empty(204, Vec::new()));
    rig.call("chat.block", json!({"user_id": PEER})).await;
    rig.thread_until(conv, "the blocked banner", |thread| {
        thread["banner"] == "blocked"
    })
    .await;
    let compose = rig
        .compose_until(conv, "the blocked composer", |c| c["hint"] == "blocked")
        .await;
    assert_eq!(compose["can_send"], false);
    rig.until(
        &format!("chat_user:{PEER}"),
        "the blocked user",
        |known: &Value| known["blocked"] == true,
    )
    .await;
    let found: Value = rig.slice("chat.settings").unwrap();
    assert_eq!(found["blocked"][0]["id"], PEER);

    rig.server
        .on("DELETE", &blocks, Step::Empty(204, Vec::new()));
    rig.call("chat.unblock", json!({"user_id": PEER})).await;
    rig.thread_until(conv, "no banner", |thread| thread["banner"].is_null())
        .await;
    rig.compose_until(conv, "the composer is back", |c| c["can_send"] == true)
        .await;
    let found: Value = rig.slice("chat.settings").unwrap();
    assert_eq!(found["blocked"], json!([]));

    let filed = json!({"id": Uuid::from_u128(0x5e), "state": "open", "duplicate": false});
    rig.server.json("POST", "/chat/reports", filed);
    rig.call(
        "chat.report",
        json!({
            "conversation_id": conv,
            "seq_from": 2,
            "seq_to": 3,
            "reason": "spam",
            "comment": "junk",
        }),
    )
    .await;
    assert_eq!(
        rig.server.calls_to("POST", "/chat/reports")[0].body,
        json!({
            "conversation_id": conv,
            "seq_from": 2,
            "seq_to": 3,
            "reason": "spam",
            "comment": "junk",
        })
    );
}
