mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::{Endpoints, HISTORY_KEY, STATE_KEY, SYNC_KEY};
use serde_json::{Value, json};

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, wait_slice};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_sync_pulls_added_tracks_skips_removed_backs_off_halts_and_reconnects_ym() {
    let playlist_tracks: Arc<Mutex<Vec<String>>> =
        Arc::new(Mutex::new(vec!["soundcloud:tracks:1".to_string()]));
    let playlist_gone = Arc::new(AtomicUsize::new(0));
    let ym_mode = Arc::new(AtomicUsize::new(0));

    let pl_ref = playlist_tracks.clone();
    let gone_ref = playlist_gone.clone();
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
                    .map(|item| {
                        let urn = match item["title"].as_str().unwrap_or("") {
                            "One" => Some("soundcloud:tracks:1"),
                            "Two" => Some("soundcloud:tracks:2"),
                            "Three" => Some("soundcloud:tracks:3"),
                            _ => None,
                        };
                        json!({ "urn": urn })
                    })
                    .collect();
                Reply::json(200, &json!({ "results": results }).to_string())
            }
            ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
            ("GET", "/me/playlists") => Reply::json(200, r#"{"collection":[],"has_more":false}"#),
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("POST", "/playlists") => Reply::json(
                200,
                r#"{"urn":"soundcloud:playlists:50","title":"Yandex Music","track_count":1,"artwork_url":null,"permalink_url":"https://sc/p50","user":{"username":"Tester"}}"#,
            ),
            ("GET", "/playlists/soundcloud%3Aplaylists%3A50") => {
                if gone_ref.load(Ordering::SeqCst) > 0 {
                    return Reply::json(404, "{}");
                }
                Reply::json(200, r#"{"title":"Yandex Music"}"#)
            }
            ("GET", "/playlists/soundcloud%3Aplaylists%3A50/tracks") => {
                if gone_ref.load(Ordering::SeqCst) > 0 {
                    return Reply::json(404, "{}");
                }
                let cols: Vec<Value> = pl_ref
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|urn| json!({ "urn": urn }))
                    .collect();
                Reply::json(
                    200,
                    &json!({ "collection": cols, "has_more": false }).to_string(),
                )
            }
            ("POST", "/playlists/soundcloud%3Aplaylists%3A50/tracks") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                if let Some(urn) = body["add"].as_str() {
                    pl_ref.lock().unwrap().push(urn.to_string());
                }
                Reply::json(200, "{}")
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let ym_ref = ym_mode.clone();
    let ym = Server::start(move |hit| {
        let mode = ym_ref.load(Ordering::SeqCst);
        let auth = hit.header("authorization");
        if mode == 2 {
            return Reply::json(503, "{}");
        }
        if mode == 3 && auth != Some("OAuth fresh-token-2") {
            return Reply::json(401, "{}");
        }
        if auth != Some("OAuth old-token-1") && auth != Some("OAuth fresh-token-2") {
            return Reply::json(401, "{}");
        }
        match hit.path.as_str() {
            "/account/status" => Reply::json(200, r#"{"result":{"account":{"uid":7}}}"#),
            "/users/7/likes/tracks" => {
                let ids = match mode {
                    0 => r#"[{"id":"1","timestamp":"2024-01-01T00:00:00+00:00"}]"#,
                    1 => r#"[{"id":"2","timestamp":"2024-02-01T00:00:00+00:00"},{"id":"1","timestamp":"2024-01-01T00:00:00+00:00"}]"#,
                    _ => r#"[{"id":"3","timestamp":"2024-03-01T00:00:00+00:00"},{"id":"2","timestamp":"2024-02-01T00:00:00+00:00"},{"id":"1","timestamp":"2024-01-01T00:00:00+00:00"}]"#,
                };
                Reply::json(200, &format!(r#"{{"result":{{"library":{{"tracks":{ids}}}}}}}"#))
            }
            path if path.starts_with("/tracks?trackIds=") => Reply::json(
                200,
                r#"{"result":[
                    {"id":"1","title":"One","artists":[{"name":"A"}]},
                    {"id":"2","title":"Two","artists":[{"name":"B"}]},
                    {"id":"3","title":"Three","artists":[{"name":"C"}]}
                ]}"#,
            ),
            _ => Reply::json(404, "{}"),
        }
    })
    .await;

    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            yandex: ym.base.clone(),
            ..Endpoints::default()
        },
    ))
    .await;

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "ym_likes", "token": "old-token-1" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    let history_id = slice(&rig.app, HISTORY_KEY)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let err = rig
        .app
        .dispatch("import.sync_enable", json!({ "historyId": history_id }))
        .await
        .unwrap();
    assert_eq!(err, Value::Null);
    let sync = slice(&rig.app, SYNC_KEY);
    assert_eq!(sync["ymConnected"], true);
    assert_eq!(sync["entries"].as_array().unwrap().len(), 1);
    let first_next = sync["entries"][0]["nextAt"].as_u64().unwrap();

    ym_mode.store(1, Ordering::SeqCst);
    playlist_tracks.lock().unwrap().clear();
    rig.clock.set(first_next);
    rig.import.sync_tick().await;
    let after_pull = slice(&rig.app, SYNC_KEY);
    assert_eq!(after_pull["entries"][0]["fresh"], 1);
    assert_eq!(
        *playlist_tracks.lock().unwrap(),
        vec!["soundcloud:tracks:2".to_string()]
    );

    ym_mode.store(2, Ordering::SeqCst);
    let due2 = after_pull["entries"][0]["nextAt"].as_u64().unwrap();
    rig.clock.set(due2);
    rig.import.sync_tick().await;
    let after_fail = slice(&rig.app, SYNC_KEY);
    assert_eq!(after_fail["entries"][0]["error"], "ym_unavailable");
    assert_eq!(after_fail["entries"][0]["failures"], 1);
    let backoff1 = after_fail["entries"][0]["nextAt"].as_u64().unwrap() - due2;
    assert_eq!(backoff1, 15 * 60 * 1000);

    ym_mode.store(3, Ordering::SeqCst);
    let due3 = after_fail["entries"][0]["nextAt"].as_u64().unwrap();
    rig.clock.set(due3);
    rig.import.sync_tick().await;
    let expired = slice(&rig.app, SYNC_KEY);
    assert_eq!(expired["entries"][0]["error"], "ym_token_invalid");
    assert_eq!(expired["entries"][0]["needsReconnect"], true);

    let hits_before_halted_tick = ym.hits().len();
    rig.clock.advance(24 * 60 * 60 * 1000);
    rig.import.sync_tick().await;
    assert_eq!(
        ym.hits().len(),
        hits_before_halted_tick,
        "halted ym_token_invalid entry must not poll again"
    );

    rig.app
        .dispatch(
            "import.sync_reconnect",
            json!({
                "id": history_id,
                "token": "https://music.yandex.ru/#access_token=fresh-token-2&type=bearer"
            }),
        )
        .await
        .unwrap();
    let recovered = slice(&rig.app, SYNC_KEY);
    assert_eq!(recovered["entries"][0]["error"], Value::Null);
    assert_eq!(recovered["entries"][0]["needsReconnect"], false);
    assert_eq!(recovered["entries"][0]["fresh"], 2);
    assert_eq!(
        *playlist_tracks.lock().unwrap(),
        vec![
            "soundcloud:tracks:2".to_string(),
            "soundcloud:tracks:3".to_string()
        ]
    );

    playlist_gone.store(1, Ordering::SeqCst);
    rig.app
        .dispatch("import.sync_now", json!({ "id": history_id }))
        .await
        .unwrap();
    let missing = slice(&rig.app, SYNC_KEY);
    assert_eq!(missing["entries"][0]["error"], "target_missing");

    rig.app
        .dispatch("import.sync_acknowledge", Value::Null)
        .await
        .unwrap();
    assert_eq!(slice(&rig.app, SYNC_KEY)["entries"][0]["fresh"], 0);
    let sync_ver = rig.app.store().get(SYNC_KEY).unwrap().version;
    rig.app
        .dispatch("import.sync_acknowledge", Value::Null)
        .await
        .unwrap();
    assert_eq!(
        rig.app.store().get(SYNC_KEY).unwrap().version,
        sync_ver,
        "no-op sync_acknowledge must not rewrite import.sync"
    );

    rig.app
        .dispatch("import.sync_disable", json!({ "id": history_id }))
        .await
        .unwrap();
    assert_eq!(slice(&rig.app, SYNC_KEY)["ymConnected"], false);

    rig.app
        .dispatch("import.sync_resume", json!({ "id": history_id }))
        .await
        .unwrap();
    let resumed = slice(&rig.app, SYNC_KEY);
    assert_eq!(resumed["entries"][0]["enabled"], true);
    assert_eq!(resumed["entries"][0]["error"], "ym_token_invalid");
    assert_eq!(resumed["entries"][0]["needsReconnect"], true);
}
