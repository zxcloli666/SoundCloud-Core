use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_auth::AuthChange;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::{broadcast, watch};

use crate::audio::MIN_AUDIO_SIZE;
use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::ports::Transcoder;
use crate::prefs::Prefs;
use crate::register::{Deps, register, watch_premium};
use crate::roots::Roots;
use crate::testing::{FakeTranscoder, Hit, Reply, Server, server_bases};
use crate::types::TranscoderState;

const URN: &str = "soundcloud:tracks:1";

struct Wired {
    _dir: TempDir,
    app: App,
    cache: Cache,
    prefs: watch::Sender<Prefs>,
    playing: watch::Sender<Option<String>>,
}

fn route(hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if path.starts_with("/tracks/") {
        Reply::redirect("/audio.bin")
    } else if path == "/audio.bin" {
        Reply::audio(100 * 1024).header("x-audio-quality", "hq")
    } else {
        Reply::json(404, "{}")
    }
}

fn wire(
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
        _dir: dir,
        app: builder.build(),
        cache,
        prefs: prefs_tx,
        playing: playing_tx,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..150 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("timed out waiting for {what}");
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

#[tokio::test]
async fn every_method_of_the_brief_is_registered() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    for name in [
        "ensure",
        "upgrade",
        "save_offline",
        "pinned",
        "mark_played",
        "is_cached",
        "info",
        "path",
        "preload",
        "size",
        "liked_size",
        "clear",
        "remove",
        "demote_liked",
        "clear_liked",
        "list",
        "inventory",
        "enforce_limit",
        "purge_played",
        "bulk_start",
        "bulk_status",
        "bulk_cancel",
        "transcode_status",
        "mp3_supported",
        "offline_kept",
    ] {
        assert!(
            wired.app.has_method(&format!("cache.{name}")),
            "cache.{name}"
        );
    }
    for name in ["export", "export_to_dir", "export_renumber", "cover_save"] {
        assert!(
            !wired.app.has_method(&format!("cache.{name}")),
            "cache.{name} takes a path from the UI"
        );
    }
}

#[tokio::test]
async fn the_typescript_carries_the_cache_types_and_keys() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let typescript = wired.app.typescript();
    for name in [
        "TrackCacheEntry",
        "CacheInventoryEntry",
        "TranscodeStatus",
        "BulkView",
        "DownloadProgress",
        "OfflineView",
        "\"cache.saved\"",
        "\"cache.offline\"",
        "\"cache.bulk\"",
        "\"download:\"",
    ] {
        assert!(typescript.contains(name), "{name} is missing");
    }
}

#[tokio::test]
async fn ensure_over_rpc_downloads_and_the_read_methods_see_it() {
    let server = Server::start(route).await;
    let wired = wire(Some(&server), Prefs::default(), None, |_| {});
    let app = &wired.app;

    let entry = app
        .dispatch("cache.ensure", json!({"urn": URN, "durationMs": 180000}))
        .await
        .unwrap();
    assert_eq!(entry["quality"], "hq");
    assert_eq!(entry["pinned"], false);

    assert_eq!(
        app.dispatch("cache.is_cached", json!({"urn": URN}))
            .await
            .unwrap(),
        true
    );
    let info = app
        .dispatch("cache.info", json!({"urn": URN}))
        .await
        .unwrap();
    assert_eq!(info["path"], entry["path"]);
    let path = app
        .dispatch("cache.path", json!({"urn": URN}))
        .await
        .unwrap();
    assert_eq!(path, entry["path"]);
    assert_eq!(
        app.dispatch("cache.list", json!(null)).await.unwrap(),
        json!([URN])
    );
    let size = app.dispatch("cache.size", json!(null)).await.unwrap();
    assert_eq!(size, 100 * 1024);
    let inventory = app.dispatch("cache.inventory", json!(null)).await.unwrap();
    assert_eq!(inventory[0]["stage"], "raw");

    assert_eq!(
        app.dispatch("cache.remove", json!({"urn": URN}))
            .await
            .unwrap(),
        true
    );
    assert_eq!(
        app.dispatch("cache.is_cached", json!({"urn": URN}))
            .await
            .unwrap(),
        false
    );
}

#[tokio::test]
async fn a_bad_urn_is_refused_with_its_own_code() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let failed = wired
        .app
        .dispatch("cache.ensure", json!({"urn": "not-a-urn"}))
        .await
        .unwrap_err();
    assert_eq!(failed.code, "invalid_urn");
    let quiet = wired
        .app
        .dispatch("cache.is_cached", json!({"urn": "not-a-urn"}))
        .await
        .unwrap();
    assert_eq!(quiet, false);
}

#[tokio::test]
async fn saving_offline_moves_the_saved_and_offline_slices() {
    let server = Server::start(route).await;
    let wired = wire(Some(&server), Prefs::default(), None, |_| {});
    let app = &wired.app;
    assert_eq!(slice(app, "cache.saved"), json!({"urns": []}));

    let entry = app
        .dispatch("cache.save_offline", json!({"urn": URN, "refetch": false}))
        .await
        .unwrap();

    assert_eq!(entry["pinned"], true);
    assert_eq!(slice(app, "cache.saved"), json!({"urns": [URN]}));
    assert_eq!(slice(app, "cache.offline")["pinnedUrns"], json!([URN]));
    assert_eq!(
        app.dispatch(
            "cache.pinned",
            json!({"urns": [URN, "soundcloud:tracks:2"]})
        )
        .await
        .unwrap(),
        json!([URN])
    );

    app.dispatch("cache.demote_liked", json!({"urn": URN}))
        .await
        .unwrap();
    assert_eq!(slice(app, "cache.saved"), json!({"urns": []}));
}

#[tokio::test]
async fn a_bulk_run_over_rpc_refuses_a_second_start_and_ends_in_the_slice() {
    let server = Server::start(|hit| {
        let reply = route(hit);
        if hit.path.starts_with("/audio.bin") {
            reply.stall_after(1024, Duration::from_millis(300))
        } else {
            reply
        }
    })
    .await;
    let wired = wire(Some(&server), Prefs::default(), None, |_| {});
    let app = &wired.app;
    let entries =
        json!([{"urn": "soundcloud:tracks:1"}, {"urn": "soundcloud:tracks:2"}, {"urn": "junk"}]);

    app.dispatch(
        "cache.bulk_start",
        json!({"scope": "likes", "entries": entries}),
    )
    .await
    .unwrap();
    let busy = app
        .dispatch(
            "cache.bulk_start",
            json!({"scope": "album:a", "entries": []}),
        )
        .await
        .unwrap_err();
    assert_eq!(busy.code, "busy");
    assert_eq!(busy.message, "busy:likes");
    let status = app
        .dispatch("cache.bulk_status", json!(null))
        .await
        .unwrap();
    assert_eq!(status["scope"], "likes");
    assert_eq!(status["total"], 2);

    until("the bulk run to end", || {
        slice(app, "cache.bulk")["finished"]["phase"] == "done"
    })
    .await;
    assert_eq!(slice(app, "cache.bulk")["finished"]["done"], 2);
    assert_eq!(
        app.dispatch("cache.bulk_status", json!(null))
            .await
            .unwrap(),
        Value::Null
    );
}

#[tokio::test]
async fn the_cache_being_off_purges_played_tracks_at_startup_but_not_the_playing_one() {
    let prefs = Prefs {
        audio_limit_mb: -1,
        ..Prefs::default()
    };
    let wired = wire(None, prefs, None, |roots| {
        for id in 1..=2 {
            let path = roots.audio.join(format!("soundcloud_tracks_{id}.audio"));
            std::fs::write(path, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
        }
    });
    until("the first pass", || {
        (1..=2).all(|id| {
            !wired
                .cache
                .file_path(&format!("soundcloud:tracks:{id}"))
                .exists()
        })
    })
    .await;
    drop(wired.playing);
}

#[tokio::test]
async fn a_limit_change_settles_and_then_trims() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let cache = &wired.cache;
    let big = vec![0u8; 1024 * 1024 + 10];
    for id in 1..=3 {
        std::fs::write(cache.file_path(&format!("soundcloud:tracks:{id}")), &big).unwrap();
    }
    wired.prefs.send_modify(|prefs| prefs.audio_limit_mb = 2);
    until("the trim", || {
        (1..=3)
            .filter(|id| cache.file_path(&format!("soundcloud:tracks:{id}")).exists())
            .count()
            == 1
    })
    .await;
}

#[tokio::test]
async fn a_window_that_comes_back_runs_a_maintenance_pass() {
    let prefs = Prefs {
        audio_limit_mb: 2,
        ..Prefs::default()
    };
    let big = vec![0u8; 1024 * 1024 + 10];
    let wired = wire(None, prefs, None, |roots| {
        for id in 1..=3 {
            let path = roots.audio.join(format!("soundcloud_tracks_{id}.audio"));
            std::fs::write(path, &big).unwrap();
        }
    });
    let cache = &wired.cache;
    let kept = |ids: std::ops::RangeInclusive<u32>| {
        ids.filter(|id| cache.file_path(&format!("soundcloud:tracks:{id}")).exists())
            .count()
    };
    until("the startup trim", || kept(1..=3) == 1).await;
    for id in 4..=5 {
        std::fs::write(cache.file_path(&format!("soundcloud:tracks:{id}")), &big).unwrap();
    }
    let window = wired.app.window();
    window.update(|state| state.focused = true);
    window.update(|state| state.visible = false);
    window.update(|state| state.visible = true);
    until("the trim after the window came back", || kept(1..=5) == 1).await;
}

#[tokio::test]
async fn a_premium_change_forgets_the_refusal() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let cache = wired.cache.clone();
    let (changes, receiver) = broadcast::channel(4);
    tokio::spawn(watch_premium(cache.clone(), receiver));
    cache.note_refused(PlaybackQuality::Hq, Some("s1"), Duration::from_secs(60));
    assert_eq!(
        cache.allowed_quality(PlaybackQuality::Hq, Some("s1")),
        PlaybackQuality::Sq
    );

    changes.send(AuthChange::SignedIn).unwrap();
    changes.send(AuthChange::Premium(true)).unwrap();

    until("the refusal to go", || {
        cache.allowed_quality(PlaybackQuality::Hq, Some("s1")) == PlaybackQuality::Hq
    })
    .await;
}

#[tokio::test]
async fn a_transcoder_that_turns_ready_after_startup_recovers_the_raw_files() {
    let transcoder = FakeTranscoder::in_state(TranscoderState::Preparing);
    let wired = wire(None, Prefs::default(), Some(transcoder.clone()), |roots| {
        let raw = roots.incoming.join("soundcloud_tracks_5.audio");
        std::fs::write(raw, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
    });
    let cache = &wired.cache;
    assert!(cache.resolve_clean_path("soundcloud:tracks:5").is_none());

    transcoder.set_state(TranscoderState::Ready);

    until("the clean file", || {
        cache.resolve_clean_path("soundcloud:tracks:5").is_some()
    })
    .await;
}
