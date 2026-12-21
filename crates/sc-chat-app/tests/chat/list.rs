use sc_app::Scope;
use sc_chat::testkit::{DEVICE, ME, PEER};
use sc_chat::{ConversationKind, ConversationSummary};
use sc_chat_runtime::LIST_MAX;
use serde_json::{Value, json};

use crate::support::{Rig, Seed, chat, direct, group, id, ids, user};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signing_in_brings_the_chat_up_and_fills_the_list() {
    let peer = user(PEER, "peer");
    let public = ConversationSummary {
        kind: ConversationKind::Public,
        ..chat(0x9)
    };
    let room = ConversationSummary {
        kind: ConversationKind::Room,
        room_code: Some("abc".into()),
        ..chat(0x8)
    };
    let rig = Rig::start().await;
    rig.phase("signed_out").await;
    rig.seed(Seed {
        convs: vec![direct(0x2, &peer), group(0x3, "Band"), public, room],
        users: vec![peer],
        ..Seed::default()
    });

    rig.sign_in().await;

    let status = rig.phase("ready").await;
    assert_eq!(status["gate"], "open");
    assert_eq!(status["shown"], true);
    assert_eq!(status["user"], ME);
    assert_eq!(status["device"], DEVICE.to_string());
    let config: Value = rig.slice("chat.config").unwrap();
    assert_eq!(config["enabled"], true);
    assert_eq!(config["text_max"], 4096);
    assert_eq!(config["media"]["album_max"], 10);
    let list = rig
        .listed("the list fills", |list| ids(list).len() == 2)
        .await;
    assert_eq!(ids(&list), vec![id(0x3), id(0x2)]);
    assert_eq!(list["public_id"], id(0x9).to_string());
    assert_eq!(list["loading"], false);
    assert_eq!(rig.conv(id(0x2)).unwrap()["title"], "peer");
    assert_eq!(rig.conv(id(0x2)).unwrap()["peer"], PEER);
    assert_eq!(rig.conv(id(0x3)).unwrap()["title"], "Band");
    assert_eq!(rig.conv(id(0x9)).unwrap()["kind"], "public");
    assert_eq!(rig.conv(id(0x8)), None);

    let lanes = rig.origin.lanes();
    assert!(lanes.iter().any(|lane| lane.path == "/chat/config"));
    assert!(lanes.iter().all(|lane| lane.outer == "/chat/x"));
    assert_eq!(rig.server.calls_to("GET", "/chat/config").len(), 1);
}

#[tokio::test]
async fn signing_in_as_the_app_starts_brings_the_chat_up_once() {
    let peer = user(PEER, "peer");
    let rig = Rig::start().await;
    rig.seed(Seed {
        convs: vec![direct(0x2, &peer)],
        users: vec![peer],
        ..Seed::default()
    });

    rig.sign_in().await;

    let list = rig
        .listed("the list fills", |list| ids(list).len() == 1)
        .await;
    assert_eq!(ids(&list), vec![id(0x2)]);
    assert_eq!(rig.server.calls_to("GET", "/chat/config").len(), 1);
    assert_eq!(rig.server.calls_to("POST", "/chat/devices").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_chat_slices_stay_in_the_main_window() {
    let rig = Rig::ready().await;

    for name in [
        "chat.status",
        "chat.config",
        "chat.badge",
        "chat.list",
        "chat_conv:",
        "chat_thread:",
        "chat_msg:",
        "chat_compose:",
        "chat_typing:",
        "chat_members:",
        "chat_user:",
        "chat.search",
        "chat.settings",
        "chat.devices",
        "chat.public",
        "chat.open",
        "chat.compose_send",
    ] {
        assert!(rig.app.allows(Scope::Main, name), "{name}");
        assert!(!rig.app.allows(Scope::Shared, name), "{name}");
    }
    let mut feed = rig.app.feed(Scope::Shared);
    let shared = serde_json::to_value(feed.subscribe(vec![
        "chat.status".into(),
        "chat.list".into(),
        "chat_conv:".into(),
        "chat_thread:".into(),
        "chat_msg:".into(),
        "chat_compose:".into(),
        "chat.search".into(),
    ]))
    .unwrap();
    assert_eq!(shared["keys"], json!([]));
    assert_eq!(shared["slices"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_list_pages_and_filters_from_the_store() {
    let extra = 5;
    let total = LIST_MAX as u128 + extra;
    let convs: Vec<ConversationSummary> = (1..=total)
        .map(|n| match n % 50 {
            0 => group(n, "Group"),
            _ => chat(n),
        })
        .collect();
    let rig = Rig::seeded(Seed {
        convs,
        ..Seed::default()
    })
    .await;

    let first = rig
        .listed("the first page", |list| {
            ids(list).len() == LIST_MAX as usize
        })
        .await;
    assert_eq!(first["more"], true);
    assert_eq!(ids(&first)[0], id(total));

    rig.call("chat.list_more", Value::Null).await;
    let all = rig
        .listed("the second page", |list| ids(list).len() == total as usize)
        .await;
    assert_eq!(all["more"], false);
    assert_eq!(all["loading"], false);
    assert_eq!(rig.call("chat.list_more", Value::Null).await, Value::Null);

    rig.call("chat.set_filter", json!({"filter": "groups"}))
        .await;
    let groups = rig
        .listed("only groups", |list| {
            list["filter"] == "groups" && list["loading"] == false && !ids(list).is_empty()
        })
        .await;
    assert_eq!(ids(&groups), vec![id(200), id(150), id(100), id(50)]);
    assert_eq!(groups["more"], false);

    rig.call("chat.set_filter", json!({"filter": "all"})).await;
    let again = rig
        .listed("back to one page", |list| {
            list["filter"] == "all" && ids(list).len() == LIST_MAX as usize
        })
        .await;
    assert_eq!(again["more"], true);
}
