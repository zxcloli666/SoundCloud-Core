use std::collections::HashSet;

use sc_chat::testkit::PEER;
use serde_json::{Value, json};

use crate::support::{
    Rig, Seed, client, direct, edit_from, entry_of, id, peer_seed, posts, rows, seqs, text, user,
};

fn unique(thread: &Value) -> bool {
    let all = rows(thread);
    all.iter().collect::<HashSet<_>>().len() == all.len()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_opens_on_the_latest_page_and_pages_both_ways() {
    let rig = Rig::talking(401).await;
    let conv = id(1);

    let thread = rig.open(conv).await;
    assert_eq!(seqs(&thread), (352..=401).collect::<Vec<_>>());
    assert_eq!(thread["more_before"], true);
    assert_eq!(thread["more_after"], false);
    assert!(
        thread["rows"]
            .as_array()
            .unwrap()
            .contains(&json!("unread"))
    );
    let last = rig.msg(conv, client(401)).unwrap();
    assert_eq!(text(&last), "message 401");
    assert_eq!(last["author"], PEER);
    assert_eq!(last["mine"], false);
    assert_eq!(last["tick"], Value::Null);
    assert_eq!(last["last"], true);

    rig.call("chat.load_before", json!({"conv": conv})).await;
    let thread = rig
        .thread_until(conv, "an older page", |thread| seqs(thread).len() == 100)
        .await;
    assert_eq!(seqs(&thread)[0], 302);
    assert_eq!(thread["loading_before"], false);

    rig.call("chat.jump", json!({"conv": conv, "seq": 10}))
        .await;
    let thread = rig
        .thread_until(conv, "the jump", |thread| {
            thread["anchor"] == json!(client(10))
        })
        .await;
    assert_eq!(seqs(&thread), (2..=301).collect::<Vec<_>>());
    assert_eq!(thread["more_before"], true);
    assert_eq!(thread["more_after"], true);
    assert!(rig.msg(conv, client(401)).is_none());

    rig.server.json(
        "GET",
        &rig.messages(conv),
        json!({"messages": [], "more": false}),
    );
    rig.call("chat.load_before", json!({"conv": conv})).await;
    let thread = rig
        .thread_until(conv, "the server has nothing older", |thread| {
            thread["more_before"] == false
        })
        .await;
    assert_eq!(seqs(&thread), (2..=301).collect::<Vec<_>>());

    rig.call("chat.load_after", json!({"conv": conv})).await;
    let thread = rig
        .thread_until(conv, "a newer page", |thread| {
            seqs(thread).last() == Some(&351)
        })
        .await;
    assert_eq!(thread["more_after"], true);
    assert_eq!(seqs(&thread).len(), 300);
    assert_eq!(thread["more_before"], true);

    rig.call("chat.load_after", json!({"conv": conv})).await;
    let thread = rig
        .thread_until(conv, "the live end", |thread| thread["more_after"] == false)
        .await;
    assert_eq!(seqs(&thread), (102..=401).collect::<Vec<_>>());
    assert!(unique(&thread));

    rig.call("chat.jump", json!({"conv": conv, "seq": 400}))
        .await;
    let thread = rig
        .thread_until(conv, "a jump inside the window", |thread| {
            thread["anchor"] == json!(client(400))
        })
        .await;
    assert_eq!(seqs(&thread), (102..=401).collect::<Vec<_>>());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paging_up_past_the_local_store_reads_the_server_to_the_start() {
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    rig.deliver(2, vec![entry_of(conv, 400, posts(conv, 371..=400))])
        .await;
    let path = rig.messages(conv);
    let pages: Vec<(i64, i64)> = (0..8)
        .map(|n| ((321 - n * 50).max(1), 370 - n * 50))
        .collect();
    for &(from, to) in &pages {
        rig.server.json(
            "GET",
            &path,
            json!({"messages": posts(conv, from..=to), "more": from > 1}),
        );
    }

    let thread = rig.open(conv).await;
    assert_eq!(seqs(&thread), (371..=400).collect::<Vec<_>>());
    assert_eq!(thread["more_before"], true);

    for &(from, _) in &pages {
        rig.call("chat.load_before", json!({"conv": conv})).await;
        rig.thread_until(conv, "an older server page", |thread| {
            seqs(thread).first() == Some(&from) && thread["loading_before"] == false
        })
        .await;
    }
    let thread = rig.thread(conv).unwrap();
    assert_eq!(seqs(&thread), (1..=300).collect::<Vec<_>>());
    assert_eq!(thread["more_before"], false);
    let asked: Vec<String> = rig
        .server
        .calls_to("GET", &path)
        .into_iter()
        .map(|call| call.query)
        .collect();
    assert_eq!(asked.len(), 8);
    assert!(asked[0].contains("before=371"), "{asked:?}");
    assert!(asked[7].contains("before=21"), "{asked:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_server_start_is_remembered_and_never_asked_again() {
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    rig.deliver(2, vec![entry_of(conv, 400, posts(conv, 371..=400))])
        .await;
    let path = rig.messages(conv);
    let pages: Vec<(i64, i64)> = (0..7)
        .map(|n| ((321 - n * 50).max(50), 370 - n * 50))
        .collect();
    for &(from, to) in &pages {
        rig.server.json(
            "GET",
            &path,
            json!({"messages": posts(conv, from..=to), "more": from > 50}),
        );
    }
    rig.open(conv).await;
    for &(from, _) in &pages {
        rig.call("chat.load_before", json!({"conv": conv})).await;
        rig.thread_until(conv, "an older server page", |thread| {
            seqs(thread).first() == Some(&from) && thread["loading_before"] == false
        })
        .await;
    }
    assert_eq!(rig.thread(conv).unwrap()["more_before"], false);
    assert_eq!(rig.server.calls_to("GET", &path).len(), 7);

    rig.call("chat.close", json!({"conv": conv})).await;
    let thread = rig.open(conv).await;
    assert_eq!(seqs(&thread), (351..=400).collect::<Vec<_>>());
    for first in [301, 251, 201, 151, 101, 51, 50] {
        rig.call("chat.load_before", json!({"conv": conv})).await;
        rig.thread_until(conv, "an older local page", |thread| {
            seqs(thread).first() == Some(&first) && thread["loading_before"] == false
        })
        .await;
    }
    assert_eq!(rig.thread(conv).unwrap()["more_before"], false);
    assert_eq!(rig.server.calls_to("GET", &path).len(), 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn out_of_order_sync_keeps_the_order_and_no_duplicates() {
    let rig = Rig::talking(4).await;
    let conv = id(1);
    rig.open(conv).await;

    rig.deliver(3, vec![entry_of(conv, 7, posts(conv, 7..=7))])
        .await;
    rig.thread_until(conv, "seq 7", |thread| seqs(thread) == [2, 3, 4, 7])
        .await;
    rig.deliver(4, vec![entry_of(conv, 7, posts(conv, 5..=6))])
        .await;
    let thread = rig
        .thread_until(conv, "the gap fills", |thread| seqs(thread).len() == 6)
        .await;
    assert_eq!(seqs(&thread), [2, 3, 4, 5, 6, 7]);
    assert_eq!(rig.msg(conv, client(6)).unwrap()["first"], false);

    let thread_at = rig.version(&format!("chat_thread:{conv}")).unwrap();
    let msg_at = rig
        .version(&format!("chat_msg:{conv}:{}", client(6)))
        .unwrap();
    rig.deliver(5, vec![entry_of(conv, 7, posts(conv, 6..=6))])
        .await;
    rig.deliver(
        6,
        vec![entry_of(conv, 8, vec![edit_from(conv, 8, 3, "changed")])],
    )
    .await;
    let edited = rig
        .msg_until(conv, client(3), "the edit", |msg| text(msg) == "changed")
        .await;
    assert!(edited["edited_at"].is_number());
    let thread = rig.thread(conv).unwrap();
    assert_eq!(seqs(&thread), [2, 3, 4, 5, 6, 7]);
    assert!(unique(&thread));
    assert_eq!(rig.version(&format!("chat_thread:{conv}")), Some(thread_at));
    assert_eq!(
        rig.version(&format!("chat_msg:{conv}:{}", client(6))),
        Some(msg_at)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reads_only_move_forward() {
    let rig = Rig::talking(6).await;
    let conv = id(1);
    rig.open(conv).await;

    for (pos, seq) in (10..).zip([5, 3, 5, 6, 4]) {
        rig.call("chat.seen", json!({"conv": conv, "seq": seq}))
            .await;
        rig.deliver(pos, Vec::new()).await;
    }
    rig.call("chat.seen", json!({"conv": conv, "seq": 99}))
        .await;
    rig.deliver(30, Vec::new()).await;

    let mut sent: Vec<i64> = rig.origin.feed.asked().iter().flat_map(reads_in).collect();
    sent.dedup();
    assert_eq!(sent, [5, 6]);
}

fn reads_in(body: &Value) -> Vec<i64> {
    body["read"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|mark| mark.get(1).or_else(|| mark.get("seq"))?.as_i64())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_slices_stay_put_when_nothing_they_show_changed() {
    let peer = user(PEER, "Peer");
    let rig = Rig::seeded(Seed {
        convs: vec![direct(1, &peer), direct(2, &peer)],
        users: vec![peer],
        ..Seed::default()
    })
    .await;
    let (conv, other) = (id(1), id(2));
    rig.deliver(2, vec![entry_of(conv, 3, posts(conv, 1..=3))])
        .await;
    rig.open(conv).await;
    rig.call("chat.seen", json!({"conv": conv, "seq": 3})).await;
    rig.thread_until(conv, "unread cleared", |thread| {
        thread["unread_count"] == 0
            && !thread["rows"]
                .as_array()
                .unwrap()
                .contains(&json!("unread"))
    })
    .await;
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": "hi", "caret": 2}),
    )
    .await;
    let keys = [
        format!("chat_thread:{conv}"),
        format!("chat_msg:{conv}:{}", client(3)),
        format!("chat_compose:{conv}"),
    ];
    let before: Vec<_> = keys.iter().map(|key| rig.version(key)).collect();

    rig.deliver(3, vec![entry_of(other, 3, posts(other, 2..=3))])
        .await;
    rig.call("chat.seen", json!({"conv": conv, "seq": 3})).await;
    rig.call(
        "chat.compose_text",
        json!({"conv": conv, "text": "hi", "caret": 2}),
    )
    .await;
    rig.call("chat.load_before", json!({"conv": conv})).await;
    rig.deliver(4, Vec::new()).await;

    let after: Vec<_> = keys.iter().map(|key| rig.version(key)).collect();
    assert_eq!(before, after);
    assert!(rig.thread(other).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seen_clears_unread_separator_once_caught_up_to_bottom() {
    let rig = Rig::talking(6).await;
    let conv = id(1);

    let thread = rig.open(conv).await;
    assert!(
        thread["rows"]
            .as_array()
            .unwrap()
            .contains(&json!("unread"))
    );
    assert!(thread["unread_count"].as_u64().unwrap() > 0);

    rig.call("chat.seen", json!({"conv": conv, "seq": 4})).await;
    rig.deliver(10, Vec::new()).await;
    let partial = rig.thread(conv).unwrap();
    assert!(
        partial["rows"]
            .as_array()
            .unwrap()
            .contains(&json!("unread"))
    );

    rig.call("chat.seen", json!({"conv": conv, "seq": 6})).await;
    let cleared = rig
        .thread_until(conv, "unread cleared at bottom", |thread| {
            thread["unread_count"] == 0
                && !thread["rows"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("unread"))
        })
        .await;
    assert_eq!(cleared["first_unread"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn seen_before_focus_flushes_once_thread_is_shown() {
    let rig = Rig::talking(6).await;
    let conv = id(1);

    rig.open(conv).await;
    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "list", "conv": Value::Null}}),
    )
    .await;

    rig.call("chat.seen", json!({"conv": conv, "seq": 6})).await;
    rig.deliver(10, Vec::new()).await;
    let still_unread = rig.thread(conv).unwrap();
    assert!(
        still_unread["rows"]
            .as_array()
            .unwrap()
            .contains(&json!("unread"))
    );

    rig.call(
        "chat.show",
        json!({"nav": {"dock": false, "view": "thread", "conv": conv}}),
    )
    .await;
    let cleared = rig
        .thread_until(conv, "pending seen flushed on focus", |thread| {
            thread["unread_count"] == 0
                && !thread["rows"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("unread"))
        })
        .await;
    assert_eq!(cleared["first_unread"], Value::Null);

    rig.deliver(11, Vec::new()).await;
    let sent: Vec<i64> = rig.origin.feed.asked().iter().flat_map(reads_in).collect();
    assert!(sent.contains(&6), "{sent:?}");
}
