use sc_chat::ConvId;
use sc_chat::testkit::Step;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::send::{acked, write};
use crate::support::{Rig, client, id, rows, text};

fn refused() -> Step {
    Step::Json(400, json!({"error": "chat_invalid"}))
}

async fn failed_item(rig: &Rig, conv: ConvId, target: Uuid, kind: &str) -> Value {
    let msg = rig
        .msg_until(conv, target, &format!("a failed {kind}"), |msg| {
            msg["failed"].as_array().unwrap().len() == 1
        })
        .await;
    assert_eq!(msg["failed"][0]["kind"], kind);
    let allowed = rig
        .call("chat.actions", json!({"conv": conv, "client_id": target}))
        .await;
    assert_eq!(allowed["retry"], true);
    msg["failed"][0]["client_id"].clone()
}

async fn retry(rig: &Rig, conv: ConvId, item: Value, seq: i64) {
    let ack = rig.script("POST", &rig.messages(conv), acked(seq));
    rig.call("chat.retry", json!({"conv": conv, "client_id": item}))
        .await;
    rig.landed(ack).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_failed_kind_stays_retryable() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    let path = rig.messages(conv);
    rig.open(conv).await;

    write(&rig, conv, "first").await;
    let refusal = rig.script("POST", &path, refused());
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(refusal).await;
    let thread = rig
        .thread_until(conv, "the post row", |thread| rows(thread).len() == 3)
        .await;
    let mine = rows(&thread)[2];
    rig.msg_until(conv, mine, "a failed post", |msg| msg["tick"] == "failed")
        .await;
    retry(&rig, conv, json!(mine), 4).await;
    let sent = rig
        .msg_until(conv, mine, "the retried post", |msg| msg["tick"] == "sent")
        .await;
    assert_eq!(sent["seq"], 4);

    let refusal = rig.script("POST", &path, refused());
    rig.call(
        "chat.react",
        json!({"conv": conv, "client_id": client(3), "emoji": "🔥"}),
    )
    .await;
    rig.landed(refusal).await;
    let item = failed_item(&rig, conv, client(3), "react").await;
    retry(&rig, conv, item, 5).await;
    let reacted = rig
        .msg_until(conv, client(3), "the reaction", |msg| {
            msg["failed"] == json!([]) && msg["reactions"][0]["emoji"] == "🔥"
        })
        .await;
    assert_eq!(reacted["reactions"][0]["mine"], true);

    let refusal = rig.script("POST", &path, refused());
    rig.call(
        "chat.pin",
        json!({"conv": conv, "client_id": client(3), "pinned": true}),
    )
    .await;
    rig.landed(refusal).await;
    let item = failed_item(&rig, conv, client(3), "pin").await;
    assert_eq!(rig.msg(conv, client(3)).unwrap()["pinned"], false);
    retry(&rig, conv, item, 6).await;
    rig.msg_until(conv, client(3), "the pin", |msg| {
        msg["failed"] == json!([]) && msg["pinned"] == true
    })
    .await;
    rig.thread_until(conv, "the pin bar", |thread| thread["pins"] == json!([3]))
        .await;

    rig.call(
        "chat.compose_edit",
        json!({"conv": conv, "client_id": mine}),
    )
    .await;
    write(&rig, conv, "fixed").await;
    let refusal = rig.script("POST", &path, refused());
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(refusal).await;
    let item = failed_item(&rig, conv, mine, "edit").await;
    let compose = rig
        .compose_until(conv, "the failed edit", |c| c["hint"] == "failed")
        .await;
    assert_eq!(compose["mode"], "edit");
    assert_eq!(compose["sending"], false);
    retry(&rig, conv, item, 7).await;
    rig.compose_until(conv, "the composer after the edit", |c| c["mode"] == "new")
        .await;
    let edited = rig
        .msg_until(conv, mine, "the edit", |msg| text(msg) == "fixed")
        .await;
    assert_eq!(edited["failed"], json!([]));
}
