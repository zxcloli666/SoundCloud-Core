mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::{Endpoints, STATE_KEY};
use serde_json::{Value, json};

use common::{RigSpec, me_reply, slice, subscription_reply, wait_slice};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replaces_owned_playlist_with_409_retry_and_deletes_stale_chunks() {
    let put_calls = Arc::new(AtomicUsize::new(0));
    let deleted: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::default());
    let put_ref = put_calls.clone();
    let del_ref = deleted.clone();

    let existing_list = Arc::new(Mutex::new(vec![
        json!({
            "id": 10,
            "urn": "soundcloud:playlists:10",
            "title": "Owned Mix",
            "track_count": 2,
            "artwork_url": null,
            "permalink_url": "https://sc/p10",
            "user": { "id": 999, "urn": "soundcloud:users:999", "username": "Tester" }
        }),
        json!({
            "id": 11,
            "urn": "soundcloud:playlists:11",
            "title": "Owned Mix 2",
            "track_count": 1,
            "artwork_url": null,
            "permalink_url": "https://sc/p11",
            "user": { "id": 999, "urn": "soundcloud:users:999", "username": "Tester" }
        }),
    ]));
    let list_ref = existing_list.clone();

    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let results: Vec<Value> = body["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .map(|(i, _)| json!({ "urn": format!("soundcloud:tracks:{}", i + 1) }))
                    .collect();
                Reply::json(200, &json!({ "results": results }).to_string())
            }
            ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
            ("GET", "/me/playlists") => {
                let items = list_ref.lock().unwrap().clone();
                Reply::json(
                    200,
                    &json!({ "collection": items, "has_more": false }).to_string(),
                )
            }
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("GET", "/playlists/soundcloud%3Aplaylists%3A10/tracks") => {
                Reply::json(200, r#"{"collection":[],"sync":{"projectionRevision":7}}"#)
            }
            ("PUT", "/playlists/soundcloud%3Aplaylists%3A10") => {
                let n = put_ref.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Reply::json(409, r#"{"code":"playlist_revision_conflict"}"#)
                } else {
                    Reply::json(200, "{}")
                }
            }
            ("DELETE", "/playlists/soundcloud%3Aplaylists%3A11") => {
                del_ref
                    .lock()
                    .unwrap()
                    .push("soundcloud:playlists:11".to_string());
                Reply::json(200, "{}")
            }
            ("POST", "/playlists") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let title = body["playlist"]["title"].as_str().unwrap();
                let (id, urn) = if title == "Owned Mix" {
                    (10, "soundcloud:playlists:10")
                } else {
                    (11, "soundcloud:playlists:11")
                };
                Reply::json(
                    200,
                    &json!({
                        "id": id,
                        "urn": urn,
                        "title": title,
                        "track_count": 1,
                        "artwork_url": null,
                        "permalink_url": "https://sc/p",
                        "user": { "id": 999, "urn": "soundcloud:users:999", "username": "Tester" }
                    })
                    .to_string(),
                )
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(
        data_dir.join(sc_import::legacy::LEGACY_OWNED_FILE),
        serde_json::to_vec(&json!([
            { "owner": "soundcloud:users:999", "urn": "soundcloud:playlists:10" },
            { "owner": "soundcloud:users:999", "urn": "soundcloud:playlists:11" }
        ]))
        .unwrap(),
    )
    .unwrap();

    let rig = common::build_rig_in(
        dir,
        RigSpec::with_api(api.base.clone(), Endpoints::default()),
    )
    .await;
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "A - One\n" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "create", "name": "Owned Mix" }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    let done = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(done["result"]["playlist"]["urn"], "soundcloud:playlists:10");
    assert_eq!(put_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        *deleted.lock().unwrap(),
        vec!["soundcloud:playlists:11".to_string()]
    );
    assert_eq!(slice(&rig.app, STATE_KEY)["phase"], "done");
}
