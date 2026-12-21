use crate::common;

use std::time::Duration;

use sc_app::Change;
use sc_player::QUEUE_KEY;
use sc_rooms::clock::WallClock;
use sc_rooms::{NOTICE_EVENT, OPEN_KEY, STATE_KEY, SYNC_KEY};
use serde_json::json;

use common::http::PollGate;
use common::server::{RoomsBackendState, RoomsServer};
use common::{client, track, until};

#[tokio::test]
async fn dropping_app_while_in_room_releases_inner_and_ends_tasks() {
    let server = RoomsServer::start().await;
    let rig = client(&server, "tok-host", WallClock::System).await;
    rig.app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.open_watch", json!({ "watching": true }))
        .await
        .unwrap();
    let weak = rig.rooms.downgrade();
    assert!(weak.upgrade().is_some());

    drop(rig);
    until("rooms inner dropped with no Arc cycles", || {
        weak.upgrade().is_none()
    })
    .await;
}

#[tokio::test]
async fn account_switch_and_sign_out_leave_room_and_clear_slices() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": true }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    guest
        .app
        .dispatch("rooms.open_watch", json!({ "watching": true }))
        .await
        .unwrap();
    until("guest loaded open rooms", || {
        guest.slice(OPEN_KEY)["loaded"] == true
            && guest.slice(OPEN_KEY)["rooms"].as_array().unwrap().len() == 1
    })
    .await;
    guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["phase"], "live");

    guest.auth.set_session("tok-other").await.unwrap();
    until("account switch leaves room and clears open list", || {
        guest.slice(STATE_KEY)["phase"] == "idle"
            && guest.slice(OPEN_KEY)["loaded"] == false
            && guest.slice(OPEN_KEY)["watching"] == false
            && guest.slice(OPEN_KEY)["rooms"]
                .as_array()
                .unwrap()
                .is_empty()
    })
    .await;
    assert_eq!(guest.rooms.sync_stats().clock_offset_ms, 0);

    until("other profile loaded", || {
        guest.auth.session().user.is_some_and(|u| u.user.id == 103)
    })
    .await;
    guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("rooms.open_watch", json!({ "watching": true }))
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["phase"], "live");

    guest.auth.logout().await;
    until("sign out leaves room and stops open watch", || {
        guest.slice(STATE_KEY)["phase"] == "idle"
            && guest.slice(OPEN_KEY)["watching"] == false
            && guest.slice(OPEN_KEY)["rooms"]
                .as_array()
                .unwrap()
                .is_empty()
            && guest.slice(STATE_KEY)["error"].is_null()
    })
    .await;
    assert_eq!(guest.rooms.sync_stats().clock_offset_ms, 0);
}

#[tokio::test]
async fn superseded_enter_leaves_zombie_room_on_server() {
    let gate = PollGate::closed();
    let state = RoomsBackendState {
        create_gate: Some(gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let host = client(&server, "tok-host", WallClock::System).await;

    let app = host.app.clone();
    let join_task = tokio::spawn(async move {
        app.dispatch("rooms.create", json!({ "public": false }))
            .await
    });

    gate.wait_entered().await;
    assert_eq!(host.slice(STATE_KEY)["phase"], "connecting");

    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();
    assert_eq!(host.slice(STATE_KEY)["phase"], "idle");

    gate.release_one();
    let _ = join_task.await.unwrap();

    until("superseded create sends leave to server", || {
        server.count("DELETE", "/rooms/") >= 1
    })
    .await;
    assert_eq!(host.slice(STATE_KEY)["phase"], "idle");
    assert!(server.state.lock().unwrap().rooms.is_empty());
}

#[tokio::test]
async fn queue_suggestion_aborts_if_host_leaves_in_flight() {
    let gate = PollGate::closed();
    let state = RoomsBackendState {
        track_gate: Some(gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let host = client(&server, "tok-host", WallClock::System).await;

    host.app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();

    let app = host.app.clone();
    let q_task = tokio::spawn(async move {
        app.dispatch(
            "rooms.queue_suggestion",
            json!({ "urn": "soundcloud:tracks:2" }),
        )
        .await
    });

    gate.wait_entered().await;
    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();
    gate.release_one();

    let err = q_task.await.unwrap().unwrap_err();
    assert_eq!(err.code, "unavailable");
    assert!(
        host.slice(QUEUE_KEY)["tracks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn guest_joining_paused_room_reaches_synced_status() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    let t1 = track(1, 8.0);
    host.player.play(t1.clone(), Some(vec![t1]), None);
    until("host plays track 1", || {
        host.playing_file(1) && host.engine.is_playing()
    })
    .await;
    host.player.pause();
    until("room reports paused", || {
        host.slice(STATE_KEY)["playback"]["status"] == "paused"
    })
    .await;

    guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    until("guest loads paused track and sync status settles", || {
        guest.playing_file(1)
            && !guest.player.now().playing
            && guest.slice(SYNC_KEY)["status"] == "synced"
            && guest.slice(SYNC_KEY)["badge"]["kind"] == "synced"
    })
    .await;
}

#[tokio::test]
async fn leave_and_end_restore_guest_personal_queue() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let t1 = track(1, 8.0);
    let t2 = track(2, 8.0);
    guest.player.play(t1.clone(), Some(vec![t1, t2]), None);
    until("guest plays personal track 1", || guest.playing_file(1)).await;

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["role"], "guest");

    guest
        .app
        .dispatch("rooms.leave", json!(null))
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["phase"], "idle");
    let queue = guest.slice(QUEUE_KEY);
    assert_eq!(
        queue["tracks"],
        json!(["soundcloud:tracks:1", "soundcloud:tracks:2"])
    );
    assert!(!guest.player.now().playing);

    guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    let mut guest_bus = guest.app.store().bus().subscribe();
    server.state.lock().unwrap().rooms.remove(&code);
    server.wake();
    until("guest sees room ended", || {
        guest.slice(STATE_KEY)["phase"] == "idle"
    })
    .await;
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(Change::Event(event)) = guest_bus.recv().await
                && &*event.name == NOTICE_EVENT
                && event.payload["kind"]["kind"] == "room_ended"
            {
                return event.payload;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(ended["kind"]["had_chat"], false);
    assert_eq!(
        guest.slice(QUEUE_KEY)["tracks"],
        json!(["soundcloud:tracks:1", "soundcloud:tracks:2"])
    );
}
