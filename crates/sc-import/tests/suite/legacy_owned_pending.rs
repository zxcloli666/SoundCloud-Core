use crate::common;

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_api::testing::{Reply, Server};
use sc_import::legacy::{LEGACY_OWNED_FILE, LEGACY_PENDING_FILE};
use sc_import::{Endpoints, STATE_KEY};
use serde_json::{Value, json};

use common::{HeldClock, RigSpec, build_rig_in, me_reply, subscription_reply, wait_slice};

const START_MS: u64 = 1_700_000_000_000;
const HOUR_MS: u64 = 3_600_000;

fn playlist_json(id: u64, title: &str) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:playlists:{id}"),
        "title": title,
        "track_count": 1,
        "artwork_url": null,
        "permalink_url": format!("https://sc/p{id}"),
        "user": { "id": 999, "urn": "soundcloud:users:999", "username": "Tester" }
    })
}

async fn save_new(rig: &common::Rig, name: &str) -> Value {
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "Artist - Song\n" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "create", "name": name }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await
}

#[tokio::test]
async fn owned_playlists_migrate_to_state_import_json_and_reload_across_restart() {
    let put_calls = Arc::new(AtomicUsize::new(0));
    let post_calls = Arc::new(AtomicUsize::new(0));
    let put_ref = put_calls.clone();
    let post_ref = post_calls.clone();

    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => {
                Reply::json(200, r#"{"results":[{"urn":"soundcloud:tracks:1"}]}"#)
            }
            ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
            ("GET", "/me/playlists") => Reply::json(
                200,
                &json!({ "collection": [playlist_json(10, "Owned Mix")], "has_more": false })
                    .to_string(),
            ),
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("GET", "/playlists/soundcloud%3Aplaylists%3A10/tracks") => {
                Reply::json(200, r#"{"collection":[],"sync":{"projectionRevision":1}}"#)
            }
            ("PUT", "/playlists/soundcloud%3Aplaylists%3A10") => {
                put_ref.fetch_add(1, Ordering::SeqCst);
                Reply::json(200, "{}")
            }
            ("POST", "/playlists") => {
                post_ref.fetch_add(1, Ordering::SeqCst);
                Reply::json(200, &playlist_json(99, "Owned Mix").to_string())
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(
        data_dir.join(LEGACY_OWNED_FILE),
        serde_json::to_vec(&json!([
            { "owner": "soundcloud:users:999", "urn": "soundcloud:playlists:10" }
        ]))
        .unwrap(),
    )
    .unwrap();

    let dir = {
        let rig = build_rig_in(
            dir,
            RigSpec::with_api(api.base.clone(), Endpoints::default()),
        )
        .await;
        rig.import.flush().await.unwrap();
        let disk: Value = serde_json::from_str(
            &fs::read_to_string(rig.dir.path().join("state/import.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            disk["value"]["owned"],
            json!([{ "owner": "soundcloud:users:999", "urn": "soundcloud:playlists:10" }])
        );
        rig.dir
    };

    fs::remove_file(dir.path().join("data").join(LEGACY_OWNED_FILE)).unwrap();

    let restarted = build_rig_in(
        dir,
        RigSpec::with_api(api.base.clone(), Endpoints::default()),
    )
    .await;
    let done = save_new(&restarted, "Owned Mix").await;
    assert_eq!(done["result"]["playlist"]["urn"], "soundcloud:playlists:10");
    assert_eq!(put_calls.load(Ordering::SeqCst), 1);
    assert_eq!(post_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn pending_playlists_migrate_persist_across_restart_and_expire_after_24h() {
    let post_calls = Arc::new(AtomicUsize::new(0));
    let post_ref = post_calls.clone();

    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => {
                Reply::json(200, r#"{"results":[{"urn":"soundcloud:tracks:1"}]}"#)
            }
            ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
            ("GET", "/me/playlists") => Reply::json(200, r#"{"collection":[],"has_more":false}"#),
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("POST", "/playlists") => {
                post_ref.fetch_add(1, Ordering::SeqCst);
                Reply::json(200, &playlist_json(55, "PendingMix").to_string())
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(
        data_dir.join(LEGACY_PENDING_FILE),
        serde_json::to_vec(&json!([
            {
                "owner": "soundcloud:users:999",
                "title": "PendingMix",
                "queuedAt": START_MS
            }
        ]))
        .unwrap(),
    )
    .unwrap();

    let dir = {
        let mut spec = RigSpec::with_api(api.base.clone(), Endpoints::default());
        spec.clock = HeldClock::new(START_MS + HOUR_MS);
        let rig = build_rig_in(dir, spec).await;
        rig.import.flush().await.unwrap();
        let disk: Value = serde_json::from_str(
            &fs::read_to_string(rig.dir.path().join("state/import.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(disk["value"]["pending"][0]["title"], "PendingMix");
        assert_eq!(disk["value"]["pending"][0]["queued_at"], START_MS);
        rig.dir
    };

    fs::remove_file(dir.path().join("data").join(LEGACY_PENDING_FILE)).unwrap();

    let mut spec = RigSpec::with_api(api.base.clone(), Endpoints::default());
    spec.clock = HeldClock::new(START_MS + 2 * HOUR_MS);
    let restarted = build_rig_in(dir, spec).await;

    let pending_done = save_new(&restarted, "PendingMix").await;
    assert_eq!(post_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        pending_done["result"]["pending_creates"][0]["title"],
        "PendingMix"
    );

    restarted.clock.advance(23 * HOUR_MS);
    restarted
        .app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    let expired_done = save_new(&restarted, "PendingMix").await;
    assert_eq!(post_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        expired_done["result"]["playlist"]["urn"],
        "soundcloud:playlists:55"
    );
}
