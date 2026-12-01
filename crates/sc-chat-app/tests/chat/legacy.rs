use std::path::Path;

use sc_chat::testkit::{PEER, START_MS};
use sc_chat::{ConversationBackdrop, ConversationSummary, RoomBackdrop};
use sc_chat_app::{ChatDock, legacy_dock};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Rig, Seed, direct, id, user};

const DAY: i64 = 86_400_000;
const OTHER: Uuid = Uuid::from_u128(0xde2);

fn zustand(state: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"state": state, "version": 0})).unwrap()
}

fn prime(data: &Path, hidden: &str) {
    std::fs::create_dir_all(data).unwrap();
    let backdrop = json!({"hidden": {
        hidden: START_MS - 1_000,
        "stale:preset:old": START_MS - 8 * DAY,
    }});
    std::fs::write(data.join("sc-chat-backdrop.json"), zustand(backdrop)).unwrap();
    let quiet = json!({"quiet": {OTHER.to_string(): START_MS + DAY}});
    std::fs::write(data.join("sc-chat-devices.json"), zustand(quiet)).unwrap();
    let prefs = json!({
        "hotkey": "Alt+KeyX",
        "dockOpen": true,
        "dockWidth": 900.4,
        "tabs": [id(1), "junk", id(2), id(3), id(4), id(5)],
        "active": id(2),
        "owner": "100",
    });
    std::fs::write(data.join("sc-chat-prefs.json"), zustand(prefs)).unwrap();
}

fn seed() -> Seed {
    let peer = user(PEER, "Peer");
    let dusk = ConversationBackdrop {
        look: RoomBackdrop::Preset { id: "dusk".into() },
        by: PEER.into(),
    };
    Seed {
        convs: vec![ConversationSummary {
            backdrop: Some(dusk),
            ..direct(1, &peer)
        }],
        users: vec![peer],
        ..Seed::default()
    }
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_json_is_imported_once() {
    let conv = id(1);
    let kept = format!("{conv}:preset:dusk");
    let rig = Rig::primed(|root| prime(&root.join("data"), &kept)).await;
    let chat = rig.root().join("chat");
    let hidden = read(&chat.join("backdrop.json"));
    assert_eq!(hidden, json!({"hidden": {kept.clone(): START_MS - 1_000}}));
    let quiet = read(&chat.join("devices.json"));
    assert_eq!(quiet, json!({"quiet": {OTHER.to_string(): START_MS + DAY}}));
    let dock = legacy_dock(&rig.root().join("data")).unwrap();
    assert_eq!(
        dock,
        ChatDock {
            hotkey: "Alt+KeyX".into(),
            dock_open: true,
            dock_width: 480,
            tabs: vec![id(1), id(2), id(3), id(4)],
            active: id(2).to_string(),
            owner: Some("100".into()),
        }
    );

    rig.seed(seed());
    rig.go().await;
    rig.open(conv).await;
    rig.until(
        &format!("chat_backdrop:{conv}"),
        "the old hide holds",
        |look: &Value| look["hidden"] == true,
    )
    .await;

    prime(&rig.root().join("data"), "other:preset:new");
    let rig = rig.restart().await;
    let chat = rig.root().join("chat");
    assert_eq!(
        read(&chat.join("backdrop.json"))["hidden"],
        json!({kept: START_MS - 1_000})
    );
    assert_eq!(read(&chat.join("devices.json")), quiet);
}

#[test]
fn a_missing_or_broken_prefs_file_gives_no_dock() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(legacy_dock(dir.path()), None);
    std::fs::write(dir.path().join("sc-chat-prefs.json"), b"{broken").unwrap();
    assert_eq!(legacy_dock(dir.path()), None);
    std::fs::write(
        dir.path().join("sc-chat-prefs.json"),
        zustand(json!({"active": "nowhere", "dockWidth": "wide"})),
    )
    .unwrap();
    let dock = legacy_dock(dir.path());
    assert_eq!(dock, None);
}
