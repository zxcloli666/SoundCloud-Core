use sc_chat::ConversationSummary;
use sc_chat::testkit::{PEER, START_MS};
use sc_notify::BadgeState;
use serde_json::Value;

use crate::support::{Rig, Seed, direct, group, id, ids, request, user};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unread_chats_mentions_and_requests_reach_the_badge() {
    let peer = user(PEER, "peer");
    let loud = ConversationSummary {
        unread: 3,
        ..direct(0x1, &peer)
    };
    let mentioned = ConversationSummary {
        unread: 1,
        mentions: 1,
        ..group(0x2, "Band")
    };
    let muted = ConversationSummary {
        unread: 5,
        muted_until: Some(START_MS + 3_600_000),
        ..group(0x3, "Quiet")
    };
    let rig = Rig::seeded(Seed {
        convs: vec![loud, mentioned, muted, request(0x4, &peer)],
        users: vec![peer],
        requests: 1,
        ..Seed::default()
    })
    .await;

    let wanted = BadgeState {
        count: 3,
        mention: true,
    };
    rig.badge.until("the badge counts", wanted).await;
    let badge: Value = rig
        .until("chat.badge", "the badge slice", |badge: &Value| {
            badge["count"] == 3
        })
        .await;
    assert_eq!(badge["mention"], true);
    assert_eq!(badge["label"], wanted.label().unwrap());
    assert_eq!(badge["unread"], 2);
    assert_eq!(badge["requests"], 1);
    let seen = rig.badge.seen();
    assert!(seen.windows(2).all(|pair| pair[0] != pair[1]), "{seen:?}");
    rig.listed("the list fills", |list| ids(list).len() == 3)
        .await;
    assert_eq!(rig.conv(id(0x2)).unwrap()["mention"], true);
    assert_eq!(rig.conv(id(0x3)).unwrap()["muted"], true);
}
