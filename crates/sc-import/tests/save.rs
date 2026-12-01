mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::{Endpoints, HISTORY_KEY, STATE_KEY};
use sc_library::ListKey;
use serde_json::{Value, json};

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, track_json, wait_slice};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn saves_to_new_existing_and_likes_refreshes_library_notifies_once_and_reruns_history() {
    let created_playlists: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::default());
    let added_tracks: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::default());
    let liked_tracks: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::default());
    let my_playlists_hits = Arc::new(AtomicUsize::new(0));
    let likes_hits = Arc::new(AtomicUsize::new(0));
    let queued_mode = Arc::new(AtomicBool::new(false));

    let created_ref = created_playlists.clone();
    let added_ref = added_tracks.clone();
    let liked_ref = liked_tracks.clone();
    let pl_hits_ref = my_playlists_hits.clone();
    let likes_hits_ref = likes_hits.clone();
    let queued_ref = queued_mode.clone();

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
            ("GET", "/tracks") => Reply::json(
                200,
                &json!({
                    "collection": [
                        track_json(1, "One", "A"),
                        track_json(2, "Two", "B"),
                    ]
                })
                .to_string(),
            ),
            ("GET", "/me/playlists") => {
                pl_hits_ref.fetch_add(1, Ordering::SeqCst);
                let items = created_ref.lock().unwrap().clone();
                Reply::json(
                    200,
                    &json!({ "collection": items, "has_more": false }).to_string(),
                )
            }
            ("GET", "/me/likes/tracks") => {
                likes_hits_ref.fetch_add(1, Ordering::SeqCst);
                Reply::json(
                    200,
                    r#"{"collection":[],"has_more":false,"sync":{"status":"ready","last_completed_at":"2026-01-01T00:00:00Z"}}"#,
                )
            }
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("POST", "/playlists") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let title = body["playlist"]["title"].as_str().unwrap().to_string();
                if queued_ref.load(Ordering::SeqCst) {
                    return Reply::json(
                        200,
                        &json!({
                            "status": "queued",
                            "actionType": "create_playlist",
                            "targetUrn": "soundcloud:playlists:pending-9"
                        })
                        .to_string(),
                    );
                }
                let pl = json!({
                    "id": 101,
                    "urn": "soundcloud:playlists:101",
                    "title": title,
                    "track_count": 2,
                    "artwork_url": null,
                    "permalink_url": "https://sc/p101",
                    "user": { "id": 999, "urn": "soundcloud:users:999", "username": "Tester" }
                });
                created_ref.lock().unwrap().push(pl.clone());
                Reply::json(200, &pl.to_string())
            }
            ("POST", p) if p.starts_with("/playlists/") && p.ends_with("/tracks") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let add = body["add"].as_str().unwrap_or("").to_string();
                added_ref.lock().unwrap().push((p.to_string(), add));
                Reply::json(200, "{}")
            }
            ("POST", p) if p.starts_with("/likes/tracks/") => {
                let urn = p.trim_start_matches("/likes/tracks/").to_string();
                liked_ref.lock().unwrap().push(urn);
                Reply::json(200, "{}")
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    rig.library.open(ListKey::MyPlaylists);
    rig.library.open(ListKey::Likes);
    wait_slice(&rig.app, &ListKey::MyPlaylists.family_key(), |v| {
        v["loading"] == false
    })
    .await;
    wait_slice(&rig.app, &ListKey::Likes.family_key(), |v| {
        v["loading"] == false
    })
    .await;

    let before_pl = my_playlists_hits.load(Ordering::SeqCst);
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "A - One\nB - Two\n" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;

    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "existing", "playlistUrn": null }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    let bad_dest = slice(&rig.app, STATE_KEY);
    assert_eq!(bad_dest["phase"], "review");
    assert_eq!(bad_dest["failure"]["code"], "no_playlist_selected");

    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "create", "name": "My Mix" }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    let done = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(
        done["result"]["playlist"]["urn"],
        "soundcloud:playlists:101"
    );
    assert_eq!(done["result"]["count"], 2);
    assert_eq!(rig.notifier.alerts().len(), 1);
    assert!(rig.notifier.alerts()[0].body.contains("My Mix"));

    wait_slice(&rig.app, &ListKey::MyPlaylists.family_key(), |v| {
        v["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|u| u == "soundcloud:playlists:101"))
    })
    .await;
    assert!(my_playlists_hits.load(Ordering::SeqCst) > before_pl);

    let history = slice(&rig.app, HISTORY_KEY);
    assert_eq!(history.as_array().unwrap().len(), 1);
    let history_id = history[0]["id"].as_str().unwrap().to_string();

    rig.app
        .dispatch("import.rerun_history", json!({ "id": history_id }))
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "existing", "playlistUrn": "soundcloud:playlists:101" }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(added_tracks.lock().unwrap().len(), 2);
    assert_eq!(rig.notifier.alerts().len(), 2);

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    let before_likes = likes_hits.load(Ordering::SeqCst);
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "A - One\nB - Two\n" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app
        .dispatch("import.set_destination", json!({ "mode": "likes" }))
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(liked_tracks.lock().unwrap().len(), 2);
    assert_eq!(rig.notifier.alerts().len(), 3);
    wait_slice(&rig.app, &ListKey::Likes.family_key(), |_| {
        likes_hits.load(Ordering::SeqCst) > before_likes
    })
    .await;

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    queued_mode.store(true, Ordering::SeqCst);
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
            json!({ "mode": "create", "name": "Queued Mix" }),
        )
        .await
        .unwrap();
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    let pending_done = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(pending_done["result"]["pendingState"], "queued");
    assert_eq!(
        pending_done["result"]["pendingCreates"][0]["targetUrn"],
        "soundcloud:playlists:pending-9"
    );
}
