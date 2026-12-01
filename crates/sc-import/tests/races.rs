mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_api::testing::{Gate, Reply, Server};
use sc_import::{CHUNK_FAMILY, Endpoints, STATE_KEY, SYNC_KEY};
use serde_json::{Value, json};

use common::{
    Playlists, RigSpec, YmWorld, base_reply, build_rig, save_ym_likes, slice, sync_api, wait_hits,
    wait_slice,
};

fn gated_match(gate: &Gate) -> impl Fn(&sc_api::testing::Hit) -> Reply + Send + Sync + use<> {
    let gate = gate.clone();
    move |hit| {
        let reply = base_reply(hit, true);
        if hit.path.starts_with("/tracks/match") {
            reply.until(&gate)
        } else {
            reply
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_while_reading_ends_idle_not_in_error() {
    let gate = Gate::closed();
    let held = gate.clone();
    let spotify = Server::start(move |_| Reply::html(500, "<html></html>").until(&held)).await;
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
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "running").await;
    wait_hits(&spotify, "/embed/playlist/37i9dQZF1DXcBWIGoYBM5M", 1).await;
    rig.app.dispatch("import.stop", Value::Null).await.unwrap();
    gate.open();

    let ended = wait_slice(&rig.app, STATE_KEY, |v| {
        v["phase"] == "idle" || v["phase"] == "error"
    })
    .await;
    assert_eq!(ended["phase"], "idle");
    assert_eq!(ended["failure"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn double_start_makes_one_run() {
    let gate = Gate::closed();
    let api = Server::start(gated_match(&gate)).await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    let request = json!({ "kind": "text", "text": "Artist - T1\nArtist - T2" });
    let (first, second) = tokio::join!(
        rig.app.dispatch("import.start", request.clone()),
        rig.app.dispatch("import.start", request.clone()),
    );
    first.unwrap();
    second.unwrap();
    wait_hits(&api, "/tracks/match", 1).await;
    gate.open();

    let state = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(state["rowCount"], 2);
    assert_eq!(api.count("/tracks/match"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_during_save_is_refused() {
    let gate = Gate::closed();
    let held = gate.clone();
    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        if hit.method == "POST" && path == "/playlists" {
            return Reply::json(
                200,
                r#"{"urn":"soundcloud:playlists:50","title":"Mix","track_count":1,"permalink_url":"https://sc/p50","user":{"username":"Tester"}}"#,
            )
            .until(&held);
        }
        base_reply(hit, true)
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "Artist - T1" }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "saving").await;
    wait_hits(&api, "/playlists", 1).await;

    rig.app.dispatch("import.retry", Value::Null).await.unwrap();
    assert_eq!(slice(&rig.app, STATE_KEY)["phase"], "saving");
    gate.open();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(api.count("/tracks/match"), 1);
    assert_eq!(api.count("/playlists"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_chunk_after_discard_is_dropped() {
    let gate = Gate::closed();
    let api = Server::start(gated_match(&gate)).await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "Old - T1\nOld - T2\nOld - T3" }),
        )
        .await
        .unwrap();
    wait_hits(&api, "/tracks/match", 1).await;
    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    gate.open();

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "New - T9" }),
        )
        .await
        .unwrap();
    wait_hits(&api, "/tracks/match", 2).await;
    gate.open();
    let state = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(state["rowCount"], 1);
    let chunk = slice(&rig.app, &format!("{CHUNK_FAMILY}0"));
    assert_eq!(chunk["rows"].as_array().unwrap().len(), 1);
    assert_eq!(chunk["rows"][0]["title"], "T9");
    assert_eq!(slice(&rig.app, &format!("{CHUNK_FAMILY}1")), Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn saving_nothing_is_refused_and_owned_playlists_stay() {
    let created: Arc<Mutex<Vec<Value>>> = Arc::default();
    let deletes = Arc::new(AtomicUsize::new(0));
    let (created_ref, deletes_ref) = (created.clone(), deletes.clone());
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
            ("DELETE", _) => {
                deletes_ref.fetch_add(1, Ordering::SeqCst);
                Reply::json(200, "{}")
            }
            _ => base_reply(hit, true),
        }
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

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

    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "Artist - Miss1" }),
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

    let refused = wait_slice(&rig.app, STATE_KEY, |v| !v["failure"].is_null()).await;
    assert_eq!(refused["phase"], "review");
    assert_eq!(refused["failure"]["code"], "source_empty");
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
    assert_eq!(api.count("/playlists"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn double_sync_enable_makes_one_entry() {
    let world = Playlists::default();
    let api = sync_api(world, true).await;
    let ym = YmWorld::start("tok-1").await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), ym.endpoints())).await;
    let history_id = save_ym_likes(&rig, "tok-1").await;

    ym.hold.store(true, Ordering::SeqCst);
    let app = rig.app.clone();
    let id = history_id.clone();
    let first = tokio::spawn(async move {
        app.dispatch("import.sync_enable", json!({ "historyId": id }))
            .await
    });
    wait_slice(&rig.app, SYNC_KEY, |v| v["enabling"] == history_id.as_str()).await;
    let second = rig
        .app
        .dispatch("import.sync_enable", json!({ "historyId": history_id }))
        .await
        .unwrap();
    assert_eq!(second, Value::Null);
    ym.gate.open();
    first.await.unwrap().unwrap();

    let sync = slice(&rig.app, SYNC_KEY);
    assert_eq!(sync["entries"].as_array().unwrap().len(), 1);
    assert_eq!(sync["enabling"], Value::Null);
}
