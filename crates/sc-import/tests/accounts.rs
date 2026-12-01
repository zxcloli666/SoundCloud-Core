mod common;

use sc_api::testing::{Gate, Server};
use sc_import::{CHUNK_FAMILY, Endpoints, HISTORY_KEY, STATE_KEY, SYNC_KEY};
use serde_json::{Value, json};

use common::{
    Playlists, RigSpec, YmWorld, base_reply, build_rig, build_rig_in, save_ym_likes, slice,
    sync_api, wait_account, wait_hits, wait_slice,
};

const TEXT: &str = "Artist - T5\nArtist - T6";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logout_mid_import_stops_it_and_a_late_chunk_is_dropped() {
    let gate = Gate::closed();
    let held = gate.clone();
    let api = Server::start(move |hit| {
        let reply = base_reply(hit, true);
        if hit.path.starts_with("/tracks/match") {
            reply.until(&held)
        } else {
            reply
        }
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    rig.app
        .dispatch("import.start", json!({ "kind": "text", "text": TEXT }))
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "running").await;
    wait_hits(&api, "/tracks/match", 1).await;

    rig.auth.logout().await;
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "idle").await;
    assert_eq!(slice(&rig.app, &format!("{CHUNK_FAMILY}0")), Value::Null);

    gate.open();
    rig.auth.set_session("test-session-token").await.unwrap();
    wait_account(&rig.import, "soundcloud:users:999").await;
    let state = slice(&rig.app, STATE_KEY);
    assert_eq!(state["phase"], "idle");
    assert_eq!(state["rowCount"], 0);
    assert_eq!(slice(&rig.app, &format!("{CHUNK_FAMILY}0")), Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logout_mid_sync_drops_the_run_and_the_entry_waits_for_its_owner() {
    let world = Playlists::default();
    let api = sync_api(world.clone(), true).await;
    let ym = YmWorld::start("tok-1").await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), ym.endpoints())).await;

    let history_id = save_ym_likes(&rig, "tok-1").await;
    let enabled = rig
        .app
        .dispatch("import.sync_enable", json!({ "historyId": history_id }))
        .await
        .unwrap();
    assert_eq!(enabled, Value::Null);
    let baseline = slice(&rig.app, SYNC_KEY)["entries"][0].clone();

    ym.likes.lock().unwrap().insert(0, 2);
    ym.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    let import = rig.import.clone();
    let id = history_id.clone();
    let running = tokio::spawn(async move { import.sync_now(&id).await });
    wait_slice(&rig.app, SYNC_KEY, |v| v["running"] == history_id.as_str()).await;

    rig.auth.logout().await;
    let cleared = wait_slice(&rig.app, SYNC_KEY, |v| v["running"].is_null()).await;
    assert_eq!(cleared["entries"].as_array().unwrap().len(), 0);
    assert_eq!(cleared["ymConnected"], false);

    ym.gate.open();
    running.await.unwrap();
    assert_eq!(world.adds.load(std::sync::atomic::Ordering::SeqCst), 0);

    rig.auth.set_session("test-session-token").await.unwrap();
    let back = wait_slice(&rig.app, SYNC_KEY, |v| {
        v["entries"].as_array().is_some_and(|e| e.len() == 1)
    })
    .await;
    assert_eq!(back["entries"][0], baseline);
    assert_eq!(back["ymConnected"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn account_switch_leaves_no_old_data_and_the_owner_gets_everything_back() {
    let world = Playlists::default();
    let api = sync_api(world.clone(), true).await;
    let ym = YmWorld::start("tok-1").await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), ym.endpoints())).await;

    let history_id = save_ym_likes(&rig, "tok-1").await;
    rig.app
        .dispatch("import.sync_enable", json!({ "historyId": history_id }))
        .await
        .unwrap();
    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch("import.start", json!({ "kind": "text", "text": TEXT }))
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.import.flush().await.unwrap();

    rig.auth.set_session("session-b").await.unwrap();
    wait_account(&rig.import, "soundcloud:users:222").await;
    let state = slice(&rig.app, STATE_KEY);
    assert_eq!(state["phase"], "idle");
    assert_eq!(state["rowCount"], 0);
    assert_eq!(slice(&rig.app, &format!("{CHUNK_FAMILY}0")), Value::Null);
    assert_eq!(slice(&rig.app, HISTORY_KEY), json!([]));
    let sync = slice(&rig.app, SYNC_KEY);
    assert_eq!(sync["entries"], json!([]));
    assert_eq!(sync["ymConnected"], false);
    assert_eq!(rig.vault_token("soundcloud:users:222"), None);

    let ym_hits = ym.server.hits().len();
    rig.app
        .dispatch("import.sync_now", json!({ "id": history_id }))
        .await
        .unwrap();
    assert_eq!(ym.server.hits().len(), ym_hits);

    rig.auth.set_session("test-session-token").await.unwrap();
    wait_account(&rig.import, "soundcloud:users:999").await;
    let back = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(back["rowCount"], 2);
    assert_eq!(slice(&rig.app, HISTORY_KEY).as_array().unwrap().len(), 1);
    let sync = wait_slice(&rig.app, SYNC_KEY, |v| v["ymConnected"] == true).await;
    assert_eq!(sync["entries"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_session_gets_its_track_details_only_after_login() {
    let first = Server::start(|hit| base_reply(hit, true)).await;
    let rig = build_rig(RigSpec::with_api(first.base.clone(), Endpoints::default())).await;
    rig.app
        .dispatch("import.start", json!({ "kind": "text", "text": TEXT }))
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.import.flush().await.unwrap();
    let dir = rig.dir;
    drop(rig.app);
    drop(rig.import);
    drop(rig.auth);
    drop(rig.library);

    let second = Server::start(|hit| base_reply(hit, true)).await;
    let mut spec = RigSpec::with_api(second.base.clone(), Endpoints::default());
    spec.logged_in = false;
    let restarted = build_rig_in(dir, spec).await;
    wait_account(&restarted.import, "soundcloud:users:999").await;
    wait_slice(&restarted.app, STATE_KEY, |v| v["phase"] == "review").await;
    wait_hits(&second, "/tracks", 1).await;

    let paths: Vec<String> = second
        .hits()
        .iter()
        .map(|hit| hit.path.split('?').next().unwrap().to_string())
        .collect();
    let me = paths.iter().position(|p| p == "/me").unwrap();
    let tracks = paths.iter().position(|p| p == "/tracks").unwrap();
    assert!(
        me < tracks,
        "details were asked before the account was known"
    );
}
