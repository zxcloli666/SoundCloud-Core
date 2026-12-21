use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{START_MS, Step};
use serde_json::{Value, json};

use crate::send::write;
use crate::support::{Rig, Seed, id};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_public_chat_opens_watches_and_leaves() {
    let rig = Rig::seeded_on(Seed::default(), true).await;
    let room = id(0x9b);
    let mut conversation = view(room, 0);
    conversation["kind"] = json!("public");
    conversation["peer"] = Value::Null;
    conversation["member_count"] = json!(40);
    let opened = json!({
        "conversation": conversation,
        "online": 12,
        "mute": null,
        "newcomer": {"until": START_MS + 60_000, "body_max": 20},
    });
    rig.server.json("POST", "/chat/public/open", opened);
    let watch = rig.script("POST", "/chat/public/watch", Step::Empty(204, Vec::new()));

    let joined = rig.call("chat.public_open", Value::Null).await;
    assert_eq!(joined, json!(room));
    let public: Value = rig
        .until("chat.public", "the room", |public: &Value| {
            public["id"] == json!(room)
        })
        .await;
    assert_eq!(public["online"], 12);
    assert_eq!(public["newcomer_body_max"], 20);
    assert_eq!(public["newcomer_until"], START_MS + 60_000);
    rig.thread_until(room, "the room thread", |thread| thread["load"] == "ready")
        .await;
    rig.taken(watch).await;

    write(&rig, room, "this line is longer than twenty").await;
    let compose = rig
        .compose_until(room, "the newcomer limit", |c| c["hint"] == "newcomer")
        .await;
    assert_eq!(compose["can_send"], false);
    rig.clock.pass("the newcomer window", 60_000).await;
    rig.compose_until(room, "the limit lifts", |c| c["can_send"] == true)
        .await;

    let leave = rig.script("DELETE", "/chat/public/watch", Step::Empty(204, Vec::new()));
    rig.call("chat.close", json!({"conv": room})).await;
    rig.taken(leave).await;
}
