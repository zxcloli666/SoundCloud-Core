use std::sync::Arc;

use sc_rpc::{
    ClientMsg, EventMsg, ServerMsg, SliceMsg, SnapshotMsg, family_of, is_family, is_name,
};
use serde_json::json;

#[test]
fn server_messages() {
    let slice = SliceMsg {
        key: "player.now".into(),
        version: 7,
        value: Arc::new(json!({ "urn": "a" })),
    };
    assert_eq!(
        serde_json::to_value(ServerMsg::Slice(slice.clone())).unwrap(),
        json!({ "type": "slice", "key": "player.now", "version": 7, "value": { "urn": "a" } })
    );
    let snapshot = ServerMsg::Snapshot(SnapshotMsg {
        keys: vec!["player.now".into()],
        slices: vec![slice],
    });
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap(),
        json!({
            "type": "snapshot",
            "keys": ["player.now"],
            "slices": [{ "key": "player.now", "version": 7, "value": { "urn": "a" } }],
        })
    );
    let event = ServerMsg::Event(EventMsg {
        name: "chat.typing".into(),
        payload: Arc::new(json!(1)),
    });
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({ "type": "event", "name": "chat.typing", "payload": 1 })
    );
}

#[test]
fn client_messages() {
    let msg: ClientMsg =
        serde_json::from_value(json!({ "type": "subscribe", "keys": ["player.now", "track:"] }))
            .unwrap();
    assert_eq!(
        msg,
        ClientMsg::Subscribe {
            keys: vec!["player.now".into(), "track:".into()]
        }
    );
    let msg: ClientMsg =
        serde_json::from_value(json!({ "type": "unsubscribe", "keys": [] })).unwrap();
    assert_eq!(msg, ClientMsg::Unsubscribe { keys: vec![] });
}

#[test]
fn names() {
    assert!(is_name("app.info"));
    assert!(is_name("window.set_fullscreen"));
    assert!(is_name("settings.audio.eq"));
    assert!(!is_name("info"));
    assert!(!is_name("App.info"));
    assert!(!is_name("app."));
    assert!(!is_name("track:x"));
    assert!(is_family("track:"));
    assert!(!is_family("track"));
    assert!(!is_family("track:x"));
    assert_eq!(family_of("track:soundcloud:tracks:1"), Some("track:"));
    assert_eq!(family_of("player.now"), None);
}
