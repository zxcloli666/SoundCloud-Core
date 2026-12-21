use crate::common;

use std::fs;
use std::sync::Arc;

use sc_api::testing::{Reply, Server};
use sc_import::legacy::LEGACY_SYNC_ALT_FILE;
use sc_import::{Endpoints, MemoryVault, SYNC_KEY, TokenVault};
use serde_json::{Value, json};

use common::{RigSpec, build_rig_in, me_reply, slice, subscription_reply, wait_slice};

const START_MS: u64 = 1_700_000_000_000;
const HOUR_MS: u64 = 3_600_000;

#[tokio::test]
async fn hyphenated_import_sync_json_migrates_scrubs_token_and_reloads_across_restart() {
    let secret = "y0_HYPHEN_LEGACY_TOKEN_4242";
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();

    fs::write(
        data_dir.join(LEGACY_SYNC_ALT_FILE),
        serde_json::to_vec(&json!({
            "ymToken": secret,
            "entries": [{
                "id": "sync-legacy-1",
                "title": "YM Favorites",
                "kind": "ym_likes",
                "request": { "kind": "ym_likes", "token": secret },
                "target": { "mode": "playlist", "urns": ["soundcloud:playlists:77"] },
                "baseTitle": "YM Favorites",
                "enabled": true,
                "seen": ["track-a"],
                "added": ["soundcloud:tracks:7"],
                "latest": [],
                "removed": [],
                "lastAt": START_MS,
                "nextAt": START_MS + 6 * HOUR_MS,
                "fresh": 0,
                "error": null,
                "failures": 0
            }]
        }))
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

    let vault = Arc::new(MemoryVault::default());
    let dir = {
        let mut spec = RigSpec::with_api(api.base.clone(), Endpoints::default());
        spec.vault = vault.clone();
        let rig = build_rig_in(dir, spec).await;
        wait_slice(&rig.app, SYNC_KEY, |v| {
            v["ym_connected"] == true
                && v["entries"]
                    .as_array()
                    .is_some_and(|list| list.len() == 1 && list[0]["id"] == "sync-legacy-1")
        })
        .await;
        assert_eq!(
            vault.load("soundcloud:users:999").unwrap().as_deref(),
            Some(secret)
        );
        let scrubbed =
            fs::read_to_string(rig.dir.path().join("data").join(LEGACY_SYNC_ALT_FILE)).unwrap();
        assert!(!scrubbed.contains(secret));

        rig.import.flush().await.unwrap();
        let persisted = fs::read_to_string(rig.dir.path().join("state/import.json")).unwrap();
        assert!(!persisted.contains(secret));
        let disk: Value = serde_json::from_str(&persisted).unwrap();
        assert_eq!(disk["value"]["sync"][0]["id"], "sync-legacy-1");
        assert_eq!(disk["value"]["sync"][0]["owner"], "soundcloud:users:999");
        rig.dir
    };

    fs::remove_file(dir.path().join("data").join(LEGACY_SYNC_ALT_FILE)).unwrap();

    let mut spec = RigSpec::with_api(api.base.clone(), Endpoints::default());
    spec.vault = vault;
    let restarted = build_rig_in(dir, spec).await;
    wait_slice(&restarted.app, SYNC_KEY, |v| {
        v["ym_connected"] == true
            && v["entries"]
                .as_array()
                .is_some_and(|list| list.len() == 1 && list[0]["id"] == "sync-legacy-1")
    })
    .await;
    assert_eq!(
        slice(&restarted.app, SYNC_KEY)["entries"][0]["title"],
        "YM Favorites"
    );
}
