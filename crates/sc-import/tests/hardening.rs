mod common;

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::legacy::{LEGACY_HISTORY_FILE, LEGACY_SYNC_FILE};
use sc_import::{Endpoints, HISTORY_KEY, STATE_KEY, SYNC_KEY};
use serde_json::{Value, json};

use common::{RigSpec, base_reply, build_rig, build_rig_in, slice, wait_account, wait_slice};

fn legacy_dir() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    (dir, data)
}

fn sync_entry(id: &str) -> Value {
    json!({
        "id": id,
        "title": "Yandex Music",
        "kind": "ym_likes",
        "request": { "kind": "ym_likes" },
        "target": { "mode": "likes" },
        "enabled": true,
        "lastAt": 1_700_000_000_000u64,
        "nextAt": 1_700_021_600_000u64
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_broken_legacy_entry_is_skipped_and_the_rest_survives() {
    let (dir, data) = legacy_dir();
    let good = |id: &str| json!({ "id": id, "at": 1_700_000_000_000u64, "kind": "text", "title": id, "total": 1, "found": 1 });
    fs::write(
        data.join(LEGACY_HISTORY_FILE),
        serde_json::to_vec(&json!([
            good("h1"),
            { "id": "bad", "kind": "no_such_kind" },
            good("h2")
        ]))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data.join(LEGACY_SYNC_FILE),
        serde_json::to_vec(&json!({
            "entries": [sync_entry("s1"), { "id": "broken" }, sync_entry("s2")]
        }))
        .unwrap(),
    )
    .unwrap();

    let api = Server::start(|hit| base_reply(hit, true)).await;
    let rig = build_rig_in(
        dir,
        RigSpec::with_api(api.base.clone(), Endpoints::default()),
    )
    .await;
    wait_account(&rig.import, "soundcloud:users:999").await;

    let history = wait_slice(&rig.app, HISTORY_KEY, |v| {
        v.as_array().is_some_and(|a| !a.is_empty())
    })
    .await;
    let ids: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["h1", "h2"]);
    let sync = slice(&rig.app, SYNC_KEY);
    assert_eq!(sync["entries"].as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_now_is_refused_without_star() {
    let (dir, data) = legacy_dir();
    fs::write(
        data.join(LEGACY_SYNC_FILE),
        serde_json::to_vec(&json!({ "ymToken": "tok-1", "entries": [sync_entry("s1")] })).unwrap(),
    )
    .unwrap();
    let api = Server::start(|hit| base_reply(hit, false)).await;
    let ym = Server::start(|_| Reply::json(200, "{}")).await;
    let mut spec = RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            yandex: ym.base.clone(),
            ..Endpoints::default()
        },
    );
    spec.premium = false;
    let rig = build_rig_in(dir, spec).await;
    wait_account(&rig.import, "soundcloud:users:999").await;
    wait_slice(&rig.app, SYNC_KEY, |v| {
        v["entries"].as_array().is_some_and(|a| a.len() == 1)
    })
    .await;

    rig.app
        .dispatch("import.sync_now", json!({ "id": "s1" }))
        .await
        .unwrap();
    assert!(ym.hits().is_empty());
    let entry = slice(&rig.app, SYNC_KEY)["entries"][0].clone();
    assert_eq!(entry["failures"], 0);
    assert_eq!(entry["error"], Value::Null);
    assert_eq!(slice(&rig.app, SYNC_KEY)["running"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_409_retry_after_is_capped() {
    let created: Arc<Mutex<Vec<Value>>> = Arc::default();
    let puts = Arc::new(AtomicUsize::new(0));
    let (created_ref, puts_ref) = (created.clone(), puts.clone());
    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("POST", "/playlists") => {
                let pl = json!({
                    "urn": "soundcloud:playlists:77",
                    "title": "Mix",
                    "track_count": 1,
                    "permalink_url": "https://sc/p77",
                    "user": { "username": "User999" }
                });
                created_ref.lock().unwrap().push(pl.clone());
                Reply::json(200, &pl.to_string())
            }
            ("GET", "/me/playlists") => Reply::json(
                200,
                &json!({ "collection": created_ref.lock().unwrap().clone(), "has_more": false })
                    .to_string(),
            ),
            ("GET", "/playlists/soundcloud%3Aplaylists%3A77/tracks") => Reply::json(
                200,
                r#"{"collection":[],"has_more":false,"sync":{"projectionRevision":3}}"#,
            ),
            ("PUT", _) => {
                if puts_ref.fetch_add(1, Ordering::SeqCst) == 0 {
                    Reply::json(409, "{}").header("Retry-After", "86400")
                } else {
                    Reply::json(200, "{}")
                }
            }
            _ => base_reply(hit, true),
        }
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    for _ in 0..2 {
        rig.app
            .dispatch(
                "import.start",
                json!({ "kind": "text", "text": "Artist - T1" }),
            )
            .await
            .unwrap();
        wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
        rig.app
            .dispatch(
                "import.set_destination",
                json!({ "mode": "create", "name": "Mix" }),
            )
            .await
            .unwrap();
        rig.app.dispatch("import.save", Value::Null).await.unwrap();
        wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
        rig.app
            .dispatch("import.discard", Value::Null)
            .await
            .unwrap();
    }
    assert_eq!(puts.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_oversized_third_party_reply_is_refused() {
    let spotify = Server::start(|_| Reply::html(200, &"a".repeat(21 * 1024 * 1024))).await;
    let api = Server::start(|hit| base_reply(hit, true)).await;
    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            spotify: spotify.base.clone(),
            ..Endpoints::default()
        },
    ))
    .await;

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "link", "url": "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M" }),
        )
        .await
        .unwrap();
    let ended = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(ended["failure"]["code"], "source_unavailable");
    assert_eq!(spotify.hits().len(), 1);
}
