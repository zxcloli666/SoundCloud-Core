use crate::common;

use std::sync::Arc;

use sc_app::Scope;
use sc_rpc::{ServerMsg, SliceMsg, SnapshotMsg};
use serde_json::json;
use tokio::time::{Duration, timeout};

fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| key.to_string()).collect()
}

fn slice(msg: Option<ServerMsg>) -> SliceMsg {
    match msg {
        Some(ServerMsg::Slice(slice)) => slice,
        other => panic!("not a slice: {other:?}"),
    }
}

fn snapshot(msg: ServerMsg) -> SnapshotMsg {
    match msg {
        ServerMsg::Snapshot(snapshot) => snapshot,
        other => panic!("not a snapshot: {other:?}"),
    }
}

async fn quiet(feed: &mut sc_app::Feed) -> bool {
    timeout(Duration::from_millis(50), feed.next())
        .await
        .is_err()
}

#[tokio::test]
async fn fan_out_by_keys() {
    let mut builder = common::builder(&Arc::default());
    let now = builder.slice("player.now", 0u32);
    let volume = builder.slice("player.volume", 0u32);
    let tracks = builder.family::<u32>("track:");
    let typing = builder.event::<String>("chat.typing");
    let app = builder.build();

    let mut player = app.feed(Scope::Main);
    let mut library = app.feed(Scope::Main);
    let first = snapshot(player.subscribe(keys(&["player.now", "chat.typing"])));
    assert_eq!(first.keys, keys(&["player.now", "chat.typing"]));
    assert_eq!(first.slices.len(), 1);
    snapshot(library.subscribe(keys(&["track:", "player.now"])));

    volume.set(3);
    now.set(1);
    tracks.set("a", 7);
    typing.emit(&"someone".to_owned());

    assert_eq!(*slice(player.next().await).value, json!(1));
    match player.next().await {
        Some(ServerMsg::Event(event)) => {
            assert_eq!(&*event.name, "chat.typing");
            assert_eq!(*event.payload, json!("someone"));
        }
        other => panic!("not an event: {other:?}"),
    }
    assert!(quiet(&mut player).await);

    assert_eq!(&*slice(library.next().await).key, "player.now");
    let entity = slice(library.next().await);
    assert_eq!((&*entity.key, &*entity.value), ("track:a", &json!(7)));
    assert!(quiet(&mut library).await);

    library.unsubscribe(&keys(&["track:"]));
    tracks.set("a", 8);
    now.set(2);
    assert_eq!(*slice(library.next().await).value, json!(2));
}

#[tokio::test]
async fn removal_is_a_null_patch() {
    let mut builder = common::builder(&Arc::default());
    let tracks = builder.family::<u32>("track:");
    let app = builder.build();
    let mut feed = app.feed(Scope::Main);
    tracks.set("a", 1);
    feed.subscribe(keys(&["track:a"]));
    tracks.remove("a");
    assert_eq!(*slice(feed.next().await).value, serde_json::Value::Null);
}

#[tokio::test]
async fn changes_before_the_snapshot_are_not_repeated() {
    let mut builder = common::builder(&Arc::default());
    let now = builder.slice("player.now", 0u32);
    let app = builder.build();
    let mut feed = app.feed(Scope::Main);
    now.set(1);
    now.set(2);
    let first = snapshot(feed.subscribe(keys(&["player.now"])));
    assert_eq!(*first.slices[0].value, json!(2));
    assert!(quiet(&mut feed).await);
    now.set(3);
    assert_eq!(*slice(feed.next().await).value, json!(3));
}

#[tokio::test]
async fn lagged_feed_resyncs_from_a_snapshot() {
    let mut builder = common::builder(&Arc::default());
    let now = builder.slice("player.now", 0u32);
    let tracks = builder.family::<u32>("track:");
    let app = builder.build();

    let mut feed = app.feed(Scope::Main);
    feed.subscribe(keys(&["player.now", "track:"]));
    for n in 0..5000 {
        now.set(n);
    }
    tracks.set("a", 1);

    let resync = snapshot(feed.next().await.unwrap());
    let mut subscribed = resync.keys.clone();
    subscribed.sort();
    assert_eq!(subscribed, keys(&["player.now", "track:"]));
    let values: Vec<(&str, &serde_json::Value)> =
        resync.slices.iter().map(|s| (&*s.key, &*s.value)).collect();
    assert_eq!(
        values,
        [("player.now", &json!(4999)), ("track:a", &json!(1))]
    );
    assert!(quiet(&mut feed).await);

    now.set(1);
    assert_eq!(*slice(feed.next().await).value, json!(1));
}
