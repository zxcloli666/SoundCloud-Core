use crate::common;

use std::sync::Arc;

use sc_app::{App, Builder, Event, Family, Response, Scope, Slice};
use sc_rpc::{RpcError, ServerMsg, SliceMsg};
use serde_json::json;

struct Parts {
    open: Slice<u32>,
    private: Slice<u32>,
    tracks: Family<u32>,
    users: Family<u32>,
    ping: Event<String>,
    secret: Event<String>,
}

async fn look(_: App, _: ()) -> Result<u32, RpcError> {
    Ok(1)
}

fn shop(app: &mut Builder) -> Parts {
    let parts = Parts {
        open: app.slice("shop.open", 0),
        private: app.slice("shop.private", 0),
        tracks: app.family("track:"),
        users: app.family("user:"),
        ping: app.event("shop.ping"),
        secret: app.event("shop.secret"),
    };
    app.method("shop.look", look)
        .method("shop.buy", look)
        .route("covers", |_, _| async { Response::new(200) })
        .route("files", |_, _| async { Response::new(200) });
    app.share("shop.open")
        .share("track:")
        .share("shop.ping")
        .share("shop.look")
        .share("covers");
    parts
}

fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| key.to_string()).collect()
}

fn slice(msg: Option<ServerMsg>) -> SliceMsg {
    match msg {
        Some(ServerMsg::Slice(slice)) => slice,
        other => panic!("not a slice: {other:?}"),
    }
}

const ASKED: [&str; 8] = [
    "shop.open",
    "shop.private",
    "track:",
    "user:",
    "user:1",
    "shop.ping",
    "shop.secret",
    "window.state",
];

#[tokio::test]
async fn a_scoped_client_is_allowed_only_what_modules_share() {
    let mut builder = common::builder(&Arc::default());
    shop(&mut builder);
    let app = builder.build();
    for name in [
        "shop.open",
        "track:",
        "track:1",
        "shop.ping",
        "shop.look",
        "covers",
    ] {
        assert!(app.allows(Scope::Shared, name), "{name}");
        assert!(app.allows(Scope::Main, name), "{name}");
    }
    for name in [
        "shop.private",
        "user:",
        "user:1",
        "shop.secret",
        "shop.buy",
        "files",
        "window.state",
        "app.info",
        "no.such",
        "track",
    ] {
        assert!(!app.allows(Scope::Shared, name), "{name}");
        assert!(app.allows(Scope::Main, name), "{name}");
    }
}

#[tokio::test]
async fn a_scoped_feed_never_takes_a_main_only_key() {
    let mut builder = common::builder(&Arc::default());
    let parts = shop(&mut builder);
    let app = builder.build();
    parts.private.set(1);
    parts.tracks.set("1", 5);
    parts.users.set("1", 6);

    let mut feed = app.feed(Scope::Shared);
    let ServerMsg::Snapshot(snapshot) = feed.subscribe(keys(&ASKED)) else {
        panic!("not a snapshot");
    };
    assert_eq!(snapshot.keys, keys(&["shop.open", "track:", "shop.ping"]));
    let seen: Vec<&str> = snapshot.slices.iter().map(|s| &*s.key).collect();
    assert_eq!(seen, ["shop.open", "track:1"]);

    parts.private.set(2);
    parts.users.set("1", 7);
    parts.secret.emit(&"hidden".into());
    app.window().update(|state| state.visible = false);
    parts.open.set(3);
    let open = slice(feed.next().await);
    assert_eq!((&*open.key, &*open.value), ("shop.open", &json!(3)));

    parts.secret.emit(&"hidden".into());
    parts.ping.emit(&"hello".into());
    match feed.next().await {
        Some(ServerMsg::Event(event)) => assert_eq!(&*event.name, "shop.ping"),
        other => panic!("not the shared event: {other:?}"),
    }
}

#[tokio::test]
async fn the_main_feed_takes_every_key() {
    let mut builder = common::builder(&Arc::default());
    let parts = shop(&mut builder);
    let app = builder.build();
    parts.users.set("1", 6);
    let mut feed = app.feed(Scope::Main);
    let ServerMsg::Snapshot(snapshot) = feed.subscribe(keys(&ASKED)) else {
        panic!("not a snapshot");
    };
    assert_eq!(snapshot.keys, keys(&ASKED));
    let seen: Vec<&str> = snapshot.slices.iter().map(|s| &*s.key).collect();
    assert_eq!(
        seen,
        ["shop.open", "shop.private", "user:1", "window.state"]
    );
    parts.private.set(2);
    assert_eq!(&*slice(feed.next().await).key, "shop.private");
}

#[tokio::test]
#[should_panic(expected = "shop.typo is shared before it is registered")]
async fn only_a_registered_name_can_be_shared() {
    common::builder(&Arc::default()).module(|app| {
        shop(app);
        app.share("shop.typo");
    });
}
