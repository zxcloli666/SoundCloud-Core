use sc_chat::testkit::{START_MS, Step};
use serde_json::{Value, json};

use crate::support::{Rig, client, id, rows, text};

pub fn busy() -> Step {
    Step::Json(429, json!({"error": "chat_busy", "retry_ms": 5_000}))
}

pub fn acked(seq: i64) -> Step {
    Step::Json(
        200,
        json!({"seq": seq, "ts": START_MS + seq * 1_000, "expires_at": null}),
    )
}

pub async fn write(rig: &Rig, conv: sc_chat::ConvId, text: &str) {
    let caret = text.encode_utf16().count();
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": text, "caret": caret}),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_is_sent_acked_edited_and_deleted() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    let path = rig.messages(conv);
    rig.open(conv).await;

    write(&rig, conv, "hello **there**").await;
    let held = rig.script("POST", &path, busy());
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(held).await;
    let thread = rig
        .thread_until(conv, "the pending row", |thread| rows(thread).len() == 3)
        .await;
    let mine = rows(&thread)[2];
    let pending = rig.msg(conv, mine).unwrap();
    assert_eq!(pending["tick"], "sending");
    assert_eq!(pending["mine"], true);
    assert_eq!(pending["seq"], Value::Null);
    assert_eq!(text(&pending), "hello there");
    assert_eq!(pending["parts"][1]["bold"], true);
    let compose = rig
        .compose_until(conv, "a clean composer", |c| c["text"] == "")
        .await;
    assert_eq!(compose["mode"], "new");

    let ack = rig.script("POST", &path, acked(4));
    rig.clock.advance(5_000);
    rig.landed(ack).await;
    let sent = rig
        .msg_until(conv, mine, "the ack", |msg| msg["tick"] == "sent")
        .await;
    assert_eq!(sent["seq"], 4);
    let posts = rig.server.calls_to("POST", &path);
    assert_eq!(posts.len(), 2);
    assert!(
        posts
            .iter()
            .all(|call| call.body["client_id"] == json!(mine))
    );
    let thread = rig.thread(conv).unwrap();
    assert_eq!(rows(&thread), [client(2), client(3), mine]);

    let allowed = rig
        .call("chat.actions", json!({"conv": conv, "client_id": mine}))
        .await;
    assert_eq!(allowed["edit"], true);
    assert_eq!(allowed["delete_for_all"], true);

    rig.call(
        "chat.compose_edit",
        json!({"conv": conv, "client_id": mine}),
    )
    .await;
    let compose = rig
        .compose_until(conv, "edit mode", |c| c["mode"] == "edit")
        .await;
    assert_eq!(compose["target"], json!(mine));
    write(&rig, conv, "hello again").await;
    let held = rig.script("POST", &path, busy());
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(held).await;
    let compose = rig
        .compose_until(conv, "the edit waits for its ack", |c| c["sending"] == true)
        .await;
    assert_eq!(compose["mode"], "edit");
    assert_eq!(compose["text"], "hello again");

    let ack = rig.script("POST", &path, acked(5));
    rig.clock.advance(5_000);
    rig.landed(ack).await;
    let compose = rig
        .compose_until(conv, "the edit is done", |c| c["mode"] == "new")
        .await;
    assert_eq!(compose["text"], "");
    assert_eq!(compose["sending"], false);
    let edited = rig
        .msg_until(conv, mine, "the edited text", |msg| {
            text(msg) == "hello again"
        })
        .await;
    assert!(edited["edited_at"].is_number());

    rig.server
        .on("DELETE", &format!("{path}/4"), Step::Empty(204, Vec::new()));
    rig.call(
        "chat.delete",
        json!({"conv": conv, "client_ids": [mine], "for_all": true}),
    )
    .await;
    let deleted = rig
        .msg_until(conv, mine, "deleted for everyone", |msg| {
            msg["kind"] == "deleted"
        })
        .await;
    assert_eq!(deleted["parts"], json!([]));

    rig.call(
        "chat.delete",
        json!({"conv": conv, "client_ids": [client(2)], "for_all": false}),
    )
    .await;
    let thread = rig
        .thread_until(conv, "deleted for me", |thread| rows(thread).len() == 2)
        .await;
    assert_eq!(rows(&thread), [client(3), mine]);
    assert!(rig.msg(conv, client(2)).is_none());
    assert_eq!(rig.server.calls_to("DELETE", &format!("{path}/4")).len(), 1);
}
