use crate::common;

use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
struct Track {
    title: String,
    likes: u32,
}

fn track(title: &str) -> Track {
    Track {
        title: title.into(),
        likes: 0,
    }
}

#[tokio::test]
async fn every_change_bumps_the_version() {
    let mut builder = common::builder(&Arc::default());
    let now = builder.slice("player.now", None::<Track>);
    let app = builder.build();

    let first = app.store().get("player.now").unwrap();
    assert_eq!(*first.value, Value::Null);
    let set = now.set(Some(track("a")));
    let updated = now.update(|now| now.as_mut().unwrap().likes += 1);
    assert!(first.version < set && set < updated);

    let last = app.store().get("player.now").unwrap();
    assert_eq!(last.version, updated);
    assert_eq!(*last.value, json!({ "title": "a", "likes": 1 }));
    assert_eq!(
        now.get(),
        Some(Track {
            title: "a".into(),
            likes: 1
        })
    );
    assert!(now.read(|now| now.is_some()));
}

#[tokio::test]
async fn one_json_value_is_shared() {
    let mut builder = common::builder(&Arc::default());
    let now = builder.slice("player.now", track("a"));
    let app = builder.build();
    now.set(track("b"));
    let one = app.store().get("player.now").unwrap();
    let two = app.snapshot(&["player.now".into()]).slices.remove(0);
    assert!(Arc::ptr_eq(&one.value, &two.value));
}

#[tokio::test]
async fn family_snapshot() {
    let mut builder = common::builder(&Arc::default());
    let tracks = builder.family::<Track>("track:");
    let users = builder.family::<String>("user:");
    let now = builder.slice("player.now", 0u32);
    let app = builder.build();

    tracks.set("1", track("one"));
    tracks.set("2", track("two"));
    users.set("1", "someone".into());
    now.set(5);
    assert_eq!(
        tracks.update("2", |t| t.likes = 9),
        app.store().get("track:2").map(|s| s.version)
    );
    assert_eq!(tracks.update("3", |t| t.likes = 9), None);

    let snapshot = app.snapshot(&["track:".into(), "player.now".into(), "track:1".into()]);
    let keys: Vec<&str> = snapshot.slices.iter().map(|s| &*s.key).collect();
    assert_eq!(keys, ["player.now", "track:1", "track:2"]);
    assert_eq!(
        snapshot.version,
        snapshot.slices.iter().map(|s| s.version).max().unwrap()
    );
    assert_eq!(
        *snapshot.slices[2].value,
        json!({ "title": "two", "likes": 9 })
    );

    let mut ids = tracks.ids();
    ids.sort();
    assert_eq!(ids, ["1", "2"]);
    assert_eq!(tracks.key("1"), "track:1");
    assert_eq!(tracks.get("1"), Some(track("one")));

    assert!(tracks.remove("1").is_some());
    assert_eq!(tracks.remove("1"), None);
    let keys: Vec<String> = app
        .snapshot(&["track:".into()])
        .slices
        .iter()
        .map(|s| s.key.to_string())
        .collect();
    assert_eq!(keys, ["track:2"]);
    assert!(
        app.snapshot(&["missing.key".into(), "nope:".into()])
            .slices
            .is_empty()
    );
}

#[tokio::test]
#[should_panic(expected = "registered twice")]
async fn a_key_registers_once() {
    let mut builder = common::builder(&Arc::default());
    builder.slice("player.now", 0u32);
    builder.event::<u32>("player.now");
}
