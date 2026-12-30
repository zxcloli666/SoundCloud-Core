use sc_chat::testkit::{PEER, Step};
use serde_json::{Value, json};

use crate::send::{acked, write};
use crate::support::{Rig, client, entry_of, id, rows};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typing_comes_in_and_expires_on_the_held_clock() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    let key = format!("chat_typing:{conv}");
    rig.open(conv).await;

    let mut entry = entry_of(conv, 3, Vec::new());
    entry["typing"] = json!([PEER]);
    rig.deliver(3, vec![entry]).await;
    let typing: Value = rig
        .until(&key, "the peer types", |typing: &Value| {
            typing["names"] == json!(["Peer"])
        })
        .await;
    assert_eq!(typing["more"], 0);
    rig.clock.pass("typing expiry", 6_000).await;
    rig.absent(&key, "typing expires").await;

    let path = format!("/chat/conversations/{conv}/typing");
    let sent = rig.script("POST", &path, Step::Empty(204, Vec::new()));
    write(&rig, conv, "h").await;
    rig.taken(sent).await;
    assert!(rig.slice::<Value>(&key).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_composer_mentions_replies_and_keeps_a_draft() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    let row = format!("chat_conv:{conv}");
    rig.open(conv).await;

    write(&rig, conv, "hey @Pe").await;
    let compose = rig
        .compose_until(conv, "the mention list", |c| !c["mention"].is_null())
        .await;
    assert_eq!(compose["mention"]["query"], "Pe");
    assert_eq!(compose["mention"]["candidates"][0]["id"], PEER);
    rig.call(
        "chat.compose_pick_mention",
        json!({"conv": conv, "user_id": PEER}),
    )
    .await;
    let compose = rig
        .compose_until(conv, "the picked mention", |c| c["text"] == "hey @Peer ")
        .await;
    assert_eq!(compose["caret"], 10);
    assert!(compose["mention"].is_null());
    assert_eq!(compose["can_send"], true);

    rig.clock.pass_all("the draft timers", 800, 2).await;
    rig.until(&row, "the draft mark", |conv: &Value| conv["draft"] == true)
        .await;

    rig.call(
        "chat.compose_reply",
        json!({"conv": conv, "client_id": client(3)}),
    )
    .await;
    let compose = rig
        .compose_until(conv, "reply mode", |c| c["mode"] == "reply")
        .await;
    assert_eq!(compose["target"], json!(client(3)));
    write(&rig, conv, "sure").await;
    let ack = rig.script("POST", &rig.messages(conv), acked(4));
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(ack).await;
    let thread = rig
        .thread_until(conv, "the reply row", |thread| rows(thread).len() == 3)
        .await;
    let reply = rig
        .msg_until(conv, rows(&thread)[2], "the ack", |msg| {
            msg["tick"] == "sent"
        })
        .await;
    assert_eq!(reply["reply"]["seq"], 3);
    assert_eq!(reply["reply"]["client_id"], json!(client(3)));
    assert_eq!(reply["reply"]["snippet"], "message 3");
    let compose = rig
        .compose_until(conv, "a fresh composer", |c| c["mode"] == "new")
        .await;
    assert_eq!(compose["text"], "");
    rig.until(&row, "the draft is cleared", |conv: &Value| {
        conv["draft"] == false
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn immediate_close_and_reopen_keeps_only_the_unsent_draft() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    rig.open(conv).await;
    write(&rig, conv, "unsent").await;
    rig.call("chat.close", json!({"conv": conv})).await;
    rig.open(conv).await;
    rig.compose_until(conv, "draft restored", |compose| {
        compose["text"] == "unsent"
    })
    .await;
    let ack = rig.script("POST", &rig.messages(conv), acked(4));
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(ack).await;
    rig.call("chat.close", json!({"conv": conv})).await;
    rig.open(conv).await;
    rig.compose_until(conv, "posted draft removed", |compose| {
        compose["text"] == ""
    })
    .await;
}
