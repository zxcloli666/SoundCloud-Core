use sc_chat::ConversationSummary;
use sc_chat::testkit::Step;
use sc_notify::BadgeState;
use serde_json::Value;

use crate::support::{Rig, Seed, chat, id, ids};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_logout_clears_the_list_and_the_badge() {
    let rig = Rig::seeded(Seed {
        convs: vec![ConversationSummary {
            unread: 2,
            ..chat(0x1)
        }],
        ..Seed::default()
    })
    .await;
    rig.listed("the list fills", |list| ids(list) == vec![id(0x1)])
        .await;
    rig.badge
        .until(
            "one unread chat",
            BadgeState {
                count: 1,
                mention: false,
            },
        )
        .await;
    rig.server
        .on("DELETE", "/chat/devices/me", Step::Empty(204, Vec::new()));

    rig.call("chat.logout", Value::Null).await;

    let out = rig.phase("unbound").await;
    assert_eq!(out["gate"], "relogin");
    assert_eq!(out["shown"], true);
    rig.listed("the list empties", |list| ids(list).is_empty())
        .await;
    assert_eq!(rig.conv(id(0x1)), None);
    rig.badge.until("the badge clears", BadgeState::EMPTY).await;
    let badge: Value = rig.slice("chat.badge").unwrap();
    assert_eq!(badge["count"], 0);
    assert_eq!(rig.server.calls_to("DELETE", "/chat/devices/me").len(), 1);
    assert!(rig.auth.logged_in());
}
