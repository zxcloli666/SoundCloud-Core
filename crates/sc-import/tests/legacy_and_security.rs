mod common;

use std::fs;
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::legacy::{
    LEGACY_HISTORY_FILE, LEGACY_OWNED_FILE, LEGACY_PENDING_FILE, LEGACY_SESSION_FILE,
    LEGACY_SYNC_FILE,
};
use sc_import::{
    CHUNK_FAMILY, Endpoints, HISTORY_KEY, MemoryVault, STATE_KEY, SYNC_KEY, TokenVault,
};
use serde_json::json;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use common::{RigSpec, build_rig_in, me_reply, slice, subscription_reply, wait_slice};

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<String>>>);

struct TextVisitor(String);

impl Visit for TextVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={:?} ", field.name(), value));
    }
}

impl Subscriber for LogCapture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut visitor = TextVisitor(String::new());
        event.record(&mut visitor);
        self.0.lock().unwrap().push(visitor.0);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn legacy_imports_once_and_ym_token_never_leaks_to_slices_disk_or_logs() {
    let secret = "y0_SUPER_SECRET_YM_TOKEN_987654321";
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();

    fs::write(
        data_dir.join(LEGACY_HISTORY_FILE),
        serde_json::to_vec(&json!([
            {
                "id": "h1",
                "at": 1_700_000_000_000u64,
                "kind": "ym_likes",
                "title": "Yandex Music",
                "total": 2,
                "found": 2,
                "request": { "kind": "ym_likes", "token": secret },
                "playlistUrn": "soundcloud:playlists:10",
                "sync": {
                    "request": { "kind": "ym_likes", "token": secret },
                    "target": { "mode": "playlist", "urns": ["soundcloud:playlists:10"] }
                }
            }
        ]))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data_dir.join(LEGACY_SESSION_FILE),
        serde_json::to_vec(&json!({
            "kind": "text",
            "title": "Legacy Review",
            "rows": [{ "position": 0, "artist": "Moby", "title": "Porcelain", "urn": "soundcloud:tracks:5" }],
            "destination": { "mode": "create", "name": "Legacy Review", "playlistUrn": null },
            "total": 1,
            "at": 1_700_000_000_500u64
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data_dir.join(LEGACY_SYNC_FILE),
        serde_json::to_vec(&json!({
            "ymToken": secret,
            "entries": [{
                "id": "h1",
                "title": "Yandex Music",
                "kind": "ym_likes",
                "request": { "kind": "ym_likes", "token": secret },
                "target": { "mode": "playlist", "urns": ["soundcloud:playlists:10"] },
                "baseTitle": "Yandex Music",
                "enabled": true,
                "seen": ["abc"],
                "added": ["soundcloud:tracks:1"],
                "latest": [],
                "removed": [],
                "lastAt": 1_700_000_000_000u64,
                "nextAt": 1_700_021_600_000u64,
                "fresh": 0,
                "error": null,
                "failures": 0
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data_dir.join(LEGACY_PENDING_FILE),
        serde_json::to_vec(&json!([
            { "owner": "soundcloud:users:999", "title": "PendingMix", "queuedAt": 1_700_000_000_000u64 }
        ]))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        data_dir.join(LEGACY_OWNED_FILE),
        serde_json::to_vec(&json!([
            { "owner": "soundcloud:users:999", "urn": "soundcloud:playlists:10" }
        ]))
        .unwrap(),
    )
    .unwrap();

    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        "/tracks" => Reply::json(200, r#"{"collection":[]}"#),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let ym = Server::start(|_| Reply::json(401, "{}")).await;

    let logs = LogCapture::default();
    let _guard = tracing::subscriber::set_default(logs.clone());

    let vault = Arc::new(MemoryVault::default());
    let mut spec = RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            yandex: ym.base.clone(),
            ..Endpoints::default()
        },
    );
    spec.vault = vault.clone();

    let dir = {
        let rig = build_rig_in(dir, spec).await;
        wait_slice(&rig.app, SYNC_KEY, |v| v["ymConnected"] == true).await;
        wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
        assert_eq!(
            vault.load("soundcloud:users:999").unwrap().as_deref(),
            Some(secret)
        );
        assert_eq!(vault.load(sc_import::LEGACY_ACCOUNT).unwrap(), None);
        let moved = fs::read_to_string(rig.dir.path().join("data").join(LEGACY_SYNC_FILE)).unwrap();
        assert!(!moved.contains(secret));
        assert_eq!(slice(&rig.app, HISTORY_KEY).as_array().unwrap().len(), 1);
        assert_eq!(slice(&rig.app, STATE_KEY)["phase"], "review");
        assert_eq!(slice(&rig.app, STATE_KEY)["title"], "Legacy Review");
        assert_eq!(slice(&rig.app, SYNC_KEY)["ymConnected"], true);
        assert_eq!(
            slice(&rig.app, SYNC_KEY)["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let _ = rig
            .app
            .dispatch("import.ym_library", json!({ "token": secret }))
            .await;

        let all_slices = serde_json::to_string(&json!([
            slice(&rig.app, STATE_KEY),
            slice(&rig.app, HISTORY_KEY),
            slice(&rig.app, SYNC_KEY),
            slice(&rig.app, &format!("{CHUNK_FAMILY}0")),
        ]))
        .unwrap();
        assert!(!all_slices.contains(secret), "token leaked into a slice");

        rig.import.flush().await.unwrap();
        let state_file = fs::read_to_string(rig.dir.path().join("state/import.json")).unwrap();
        assert!(
            !state_file.contains(secret),
            "token leaked into persisted import.json"
        );
        let session_file =
            fs::read_to_string(rig.dir.path().join("state/import_session.json")).unwrap();
        assert!(!session_file.contains(secret));

        let joined_logs = logs.0.lock().unwrap().join("\n");
        assert!(!joined_logs.contains(secret), "token leaked into logs");

        rig.app
            .dispatch("import.forget_history", json!({ "id": "h1" }))
            .await
            .unwrap();
        rig.app
            .dispatch("import.discard", serde_json::Value::Null)
            .await
            .unwrap();
        rig.app
            .dispatch("import.sync_forget", json!({ "id": "h1" }))
            .await
            .unwrap();
        rig.import.flush().await.unwrap();
        rig.dir
    };

    assert!(dir.path().join("data").join(LEGACY_HISTORY_FILE).exists());
    let restarted = build_rig_in(
        dir,
        RigSpec::with_api(api.base.clone(), Endpoints::default()),
    )
    .await;
    assert_eq!(
        slice(&restarted.app, HISTORY_KEY).as_array().unwrap().len(),
        0
    );
    assert_eq!(slice(&restarted.app, STATE_KEY)["phase"], "idle");
    assert_eq!(
        slice(&restarted.app, SYNC_KEY)["entries"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
