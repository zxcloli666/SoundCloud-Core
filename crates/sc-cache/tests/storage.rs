use std::fs::{File, FileTimes};
use std::path::Path;
use std::time::{Duration, SystemTime};

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_cache::{Bases, Cache, Deps, Prefs, Roots, SAVED_KEY, register};
use sc_net::Net;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;

const WAIT: Duration = Duration::from_secs(30);

struct Harness {
    app: App,
    cache: Cache,
    net: Net,
    roots: Roots,
    prefs: watch::Sender<Prefs>,
    _playing: watch::Sender<Option<String>>,
    _dir: TempDir,
}

fn build(initial_prefs: Prefs) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let closed = "http://127.0.0.1:1";
    let api = Api::new(net.clone(), endpoints(closed, closed, closed));
    let store = Store::new(dir.path().join("state"), Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let roots = Roots::under(&dir.path().join("audio-root"));
    let (prefs, prefs_rx) = watch::channel(initial_prefs);
    let (playing, playing_rx) = watch::channel(None);
    let cache = register(
        &mut builder,
        Deps {
            net: net.clone(),
            api,
            auth,
            store,
            bases: Bases::default(),
            roots: Some(roots.clone()),
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: playing_rx,
        },
    )
    .unwrap();
    Harness {
        app: builder.build(),
        cache,
        net,
        roots,
        prefs,
        _playing: playing,
        _dir: dir,
    }
}

fn slice(app: &App, key: &str) -> Value {
    let snapshot = app.snapshot(&[key.to_string()]);
    snapshot
        .slices
        .iter()
        .find(|slice| &*slice.key == key)
        .map(|slice| (*slice.value).clone())
        .unwrap_or_else(|| panic!("{key} is not in the snapshot"))
}

fn write_aged(path: &Path, size: usize, age_secs: u64) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, vec![0x33u8; size]).unwrap();
    let at = SystemTime::now() - Duration::from_secs(age_secs);
    let times = FileTimes::new().set_accessed(at).set_modified(at);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(times)
        .unwrap();
}

#[tokio::test]
async fn refresh_saved_publishes_liked_tracks_added_after_startup() {
    let harness = build(Prefs::default());
    assert_eq!(slice(&harness.app, SAVED_KEY), json!({"urns": []}));

    let rescued = harness.roots.liked.join("soundcloud_tracks_42.audio");
    std::fs::write(&rescued, vec![0u8; 64 * 1024]).unwrap();

    harness.cache.refresh_saved();

    assert_eq!(
        slice(&harness.app, SAVED_KEY),
        json!({"urns": ["soundcloud:tracks:42"]})
    );
}

#[tokio::test]
async fn image_loop_trims_after_settle_when_image_limit_pref_changes() {
    let harness = build(Prefs {
        image_limit_mb: 0,
        ..Prefs::default()
    });
    let chunk = 800 * 1024;
    let oldest_shard = harness.net.images().dir().join("11");
    let oldest = oldest_shard.join("oldest");
    let middle_shard = harness.net.images().dir().join("22");
    let middle = middle_shard.join("middle");
    let newest = harness.net.images().dir().join("33").join("newest");
    write_aged(&oldest, chunk, 300);
    write_aged(&middle, chunk, 200);
    write_aged(&newest, chunk, 100);
    assert_eq!(harness.net.cache_size().await, (chunk * 3) as u64);

    harness
        .prefs
        .send_modify(|prefs| prefs.hover_preload = false);

    let started = Instant::now();
    harness.prefs.send_modify(|prefs| prefs.image_limit_mb = 2);
    harness.prefs.send_modify(|prefs| prefs.image_limit_mb = 1);

    let deadline = Instant::now() + WAIT;
    loop {
        if harness.net.cache_size().await <= 1024 * 1024
            && !oldest_shard.exists()
            && !middle_shard.exists()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "image_loop did not trim after image_limit_mb changed"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(700),
        "trimmed before 800 ms settle: {elapsed:?}"
    );
    assert!(!oldest.exists());
    assert!(!oldest_shard.exists());
    assert!(!middle.exists());
    assert!(!middle_shard.exists());
    assert!(newest.exists());
    assert_eq!(harness.net.cache_size().await, chunk as u64);
}
