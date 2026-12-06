use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Scope, Window};
use sc_rpc::ServerMsg;
use serde_json::json;

struct NoWindow;

impl Window for NoWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }
    fn reveal_path(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

fn builder() -> sc_app::Builder {
    let config = Config {
        version: "0.0.0".into(),
        data_dir: PathBuf::new(),
        cache_dir: PathBuf::new(),
    };
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: Arc::new(NoOpener),
        picker: Arc::new(NoPicker),
    };
    App::builder(config, tokio::runtime::Handle::current(), ports)
}

#[tokio::test]
async fn surface_registry_combines_native_and_page_and_keeps_window_state_separate() {
    let app = builder().build();
    let mut watch = app.watch_drawing();
    assert!(app.drawing());
    assert!(*watch.borrow_and_update());

    app.set_surface("main", false);
    assert!(!app.drawing());
    watch.changed().await.unwrap();
    assert!(!*watch.borrow_and_update());

    app.set_page_surface("main", 1, true);
    assert!(!app.drawing());

    app.set_surface("main", true);
    assert!(app.drawing());
    watch.changed().await.unwrap();
    assert!(*watch.borrow_and_update());

    app.set_page_surface("main", 1, false);
    assert!(!app.drawing());

    app.set_page_surface("ws:2", 2, true);
    assert!(app.drawing());
    assert!(app.window().get().visible);

    app.window().update(|w| w.visible = false);
    assert!(app.drawing());
    assert!(!app.window().get().visible);

    app.drop_page_surface("ws:2", 2);
    assert!(!app.drawing());

    app.set_page_surface("main", 1, true);
    app.set_page_surface("main", 3, true);
    app.drop_page_surface("main", 1);
    assert!(app.drawing());

    app.set_surface("app", false);
    app.drop_surface("main");
    assert!(!app.drawing());
    app.set_surface("app", true);
    assert!(app.drawing());
    app.drop_surface("app");
    assert!(!app.drawing());
}

#[tokio::test]
async fn paused_feed_drops_slices_and_coalesces_on_unpause() {
    let mut b = builder();
    let counter = b.slice("test.counter", 0u32);
    let notice = b.event::<String>("test.notice");
    let app = b.build();

    let mut feed = app.feed(Scope::Main);
    let _ = feed.subscribe(vec!["test.counter".into(), "test.notice".into()]);

    assert!(feed.set_paused(true).is_none());
    assert!(feed.is_paused());

    counter.set(1);
    counter.set(2);
    counter.set(3);
    notice.emit(&"hello".to_owned());

    let silent = tokio::time::timeout(Duration::from_millis(60), feed.next()).await;
    assert!(silent.is_err());

    let resync = feed.set_paused(false).expect("resync snapshot on unpause");
    let ServerMsg::Snapshot(snap) = resync else {
        panic!("expected snapshot");
    };
    let val = snap
        .slices
        .iter()
        .find(|s| &*s.key == "test.counter")
        .expect("counter in snapshot");
    assert_eq!(*val.value, json!(3));

    let pending = tokio::time::timeout(Duration::from_secs(1), feed.next())
        .await
        .unwrap()
        .unwrap();
    let ServerMsg::Event(ev) = pending else {
        panic!("expected queued event");
    };
    assert_eq!(&*ev.name, "test.notice");
    assert_eq!(*ev.payload, json!("hello"));

    let quiet = tokio::time::timeout(Duration::from_millis(60), feed.next()).await;
    assert!(quiet.is_err());

    assert!(counter.set_if_changed(3).is_none());
    let quiet = tokio::time::timeout(Duration::from_millis(60), feed.next()).await;
    assert!(quiet.is_err());

    assert!(counter.set_if_changed(4).is_some());
    let next = tokio::time::timeout(Duration::from_secs(1), feed.next())
        .await
        .unwrap()
        .unwrap();
    let ServerMsg::Slice(slice) = next else {
        panic!("expected slice");
    };
    assert_eq!(*slice.value, json!(4));
}

#[tokio::test]
async fn paused_feed_tracks_late_subscribes_without_sending_until_unpause() {
    let mut b = builder();
    let value = b.slice("test.late", "first".to_owned());
    let app = b.build();

    let mut feed = app.feed(Scope::Main);
    assert!(feed.set_paused(true).is_none());
    feed.track(vec!["test.late".into()]);
    value.set("second".to_owned());

    let resync = feed.set_paused(false).expect("resync includes late key");
    let ServerMsg::Snapshot(snap) = resync else {
        panic!("expected snapshot");
    };
    let entry = snap
        .slices
        .iter()
        .find(|s| &*s.key == "test.late")
        .expect("late key present");
    assert_eq!(*entry.value, json!("second"));
}
