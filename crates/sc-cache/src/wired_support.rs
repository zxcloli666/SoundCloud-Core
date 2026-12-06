use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_store::Store;
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;

use crate::cache::Cache;
use crate::ports::Transcoder;
use crate::prefs::Prefs;
use crate::register::{Deps, register};
use crate::roots::Roots;
use crate::testing::{FakeTranscoder, Hit, Reply, Server, server_bases};

pub const URN: &str = "soundcloud:tracks:1";

pub struct Wired {
    pub app: App,
    pub cache: Cache,
    pub prefs: watch::Sender<Prefs>,
    pub playing: watch::Sender<Option<String>>,
    _dir: TempDir,
}

pub fn route(hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if path.starts_with("/tracks/") {
        Reply::redirect("/audio.bin")
    } else if path == "/audio.bin" {
        Reply::audio(100 * 1024).header("x-audio-quality", "hq")
    } else {
        Reply::json(404, "{}")
    }
}

pub fn wire(
    server: Option<&Server>,
    prefs: Prefs,
    transcoder: Option<Arc<FakeTranscoder>>,
    before: impl FnOnce(&Roots),
) -> Wired {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let closed = "http://127.0.0.1:1";
    let api = Api::new(net.clone(), endpoints(closed, closed, closed));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let roots = Roots::under(&dir.path().join("audio-root"));
    roots.create().unwrap();
    before(&roots);
    let (prefs_tx, prefs_rx) = watch::channel(prefs);
    let (playing_tx, playing_rx) = watch::channel(None);
    let cache = register(
        &mut builder,
        Deps {
            net,
            api,
            auth,
            store,
            bases: server.map(server_bases).unwrap_or_default(),
            roots: Some(roots),
            transcoder: transcoder.map(|fake| fake as Arc<dyn Transcoder>),
            decryptor: None,
            prefs: prefs_rx,
            playing: playing_rx,
        },
    )
    .unwrap();
    Wired {
        app: builder.build(),
        cache,
        prefs: prefs_tx,
        playing: playing_tx,
        _dir: dir,
    }
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..150 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("timed out waiting for {what}");
}

pub fn slice(app: &App, key: &str) -> Value {
    let snapshot = app.snapshot(&[key.to_string()]);
    snapshot
        .slices
        .iter()
        .find(|slice| &*slice.key == key)
        .map(|slice| (*slice.value).clone())
        .unwrap_or_else(|| panic!("{key} is not in the snapshot"))
}
