use std::time::Duration;

use sc_app::Change;
use sc_chat::testkit::PEER;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use crate::support::{Rig, entry_of, id, post_from, seqs};

fn count_key(bus: &mut Receiver<Change>, target: &str) -> usize {
    let mut n = 0;
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && &*slice.key == target
        {
            n += 1;
        }
    }
    n
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compose_counter_flags_follow_rust_threshold() {
    let rig = Rig::talking(2).await;
    let conv = id(1);
    rig.open(conv).await;

    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": "hello", "caret": 5}),
    )
    .await;
    let short = rig
        .compose_until(conv, "short", |c| c["rich_len"] == 5)
        .await;
    assert_eq!(short["show_counter"], false);
    assert_eq!(short["over_max"], false);
    let max = short["text_max"].as_u64().unwrap() as usize;
    let threshold = (max * 85) / 100;

    let below = "a".repeat(threshold - 1);
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": below, "caret": threshold - 1}),
    )
    .await;
    let at_below = rig
        .compose_until(conv, "below threshold", |c| {
            c["rich_len"] == json!(threshold - 1)
        })
        .await;
    assert_eq!(at_below["show_counter"], false);
    assert_eq!(at_below["over_max"], false);

    let at = "a".repeat(threshold);
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": at, "caret": threshold}),
    )
    .await;
    let at_show = rig
        .compose_until(conv, "at threshold", |c| c["rich_len"] == json!(threshold))
        .await;
    assert_eq!(at_show["show_counter"], true);
    assert_eq!(at_show["over_max"], false);

    let over = "a".repeat(max + 1);
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": over, "caret": max + 1}),
    )
    .await;
    let at_over = rig
        .compose_until(conv, "over max", |c| c["rich_len"] == json!(max + 1))
        .await;
    assert_eq!(at_over["show_counter"], true);
    assert_eq!(at_over["over_max"], true);
    assert_eq!(at_over["can_send"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incoming_message_at_tail_marks_read_in_one_publish() {
    let rig = Rig::talking(3).await;
    let conv = id(1);
    rig.open(conv).await;
    rig.call("chat.seen", json!({"conv": conv, "seq": 3})).await;
    let conv_key = format!("chat_conv:{conv}");
    rig.until(&conv_key, "caught up", |c: &Value| {
        c["unread"] == 0 && c["last"]["snippet"] == "message 3"
    })
    .await;
    rig.call("chat.tail", json!({"conv": conv, "at_bottom": true}))
        .await;
    tokio::time::sleep(Duration::from_millis(40)).await;

    let mut conv_bus = rig.app.store().bus().subscribe();
    let mut badge_bus = rig.app.store().bus().subscribe();

    rig.deliver(
        3,
        vec![entry_of(
            conv,
            4,
            vec![post_from(conv, 4, PEER, "live at tail")],
        )],
    )
    .await;
    rig.thread_until(conv, "seq 4 arrived", |t| seqs(t).contains(&4))
        .await;
    rig.until(&conv_key, "preview updated", |c: &Value| {
        c["last"]["snippet"] == "live at tail"
    })
    .await;
    tokio::time::sleep(Duration::from_millis(60)).await;

    let conv_val: Value = rig.slice(&conv_key).unwrap();
    assert_eq!(conv_val["unread"], 0);
    assert_eq!(count_key(&mut conv_bus, &conv_key), 1);
    assert_eq!(count_key(&mut badge_bus, "chat.badge"), 0);

    rig.call("chat.tail", json!({"conv": conv, "at_bottom": false}))
        .await;
    rig.deliver(
        4,
        vec![entry_of(
            conv,
            5,
            vec![post_from(conv, 5, PEER, "scrolled up msg")],
        )],
    )
    .await;
    let unread_conv: Value = rig
        .until(
            &conv_key,
            "unread incremented when scrolled up",
            |c: &Value| c["unread"] == 1,
        )
        .await;
    assert_eq!(unread_conv["last"]["snippet"], "scrolled up msg");
}
