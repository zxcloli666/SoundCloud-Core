use std::time::Duration;

use serde_json::{Value, json};

use tokio::sync::broadcast::error::TryRecvError;

use crate::cache::CacheEvent;
use crate::prefs::Prefs;
use crate::testing::{Reply, Server};
use crate::wired_support::{URN, route, slice, until, wire};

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
        "\"cache.forge\"",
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
        .dispatch("cache.ensure", json!({"urn": URN, "duration_ms": 180000}))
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
    assert_eq!(slice(app, "cache.offline")["pinned_urns"], json!([URN]));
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
async fn failing_download_chain_emits_request_failed_once() {
    let server = Server::start(|_| Reply::json(500, "{}")).await;
    let wired = wire(Some(&server), Prefs::default(), None, |_| {});
    let mut events = wired.cache.subscribe();

    let err = wired
        .app
        .dispatch("cache.ensure", json!({"urn": URN}))
        .await
        .unwrap_err();
    assert!(!err.message.is_empty());

    let event = events
        .try_recv()
        .expect("expected CacheEvent::RequestFailed");
    match event {
        CacheEvent::RequestFailed {
            service,
            path,
            class,
            message,
            trace,
        } => {
            assert_eq!(service, "stream");
            assert_eq!(path, format!("/stream/{URN}"));
            assert_eq!(class, "download_chain");
            assert!(!message.is_empty());
            assert!(!trace.is_empty());
        }
    }
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty));
}
