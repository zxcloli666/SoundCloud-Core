use crate::common;

use std::time::Duration;

use sc_rooms::clock::WallClock;
use sc_rooms::{CHAT_KEY, OPEN_KEY, STATE_KEY, SYNC_KEY};
use serde_json::json;

use common::http::PollGate;
use common::server::{RoomsBackendState, RoomsServer};
use common::{client, client_with_timing, fast_timing, until};

#[tokio::test]
async fn create_join_open_list_and_visibility_rotation() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let created = host
        .app
        .dispatch(
            "rooms.create",
            json!({ "public": false, "title": "  Night   Mix  " }),
        )
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();
    assert_eq!(created["phase"], "live");
    assert_eq!(created["role"], "host");
    assert_eq!(created["public"], false);
    assert_eq!(created["title"], "Night Mix");

    let empty_open = guest
        .app
        .dispatch("rooms.open_list", json!(null))
        .await
        .unwrap();
    assert_eq!(empty_open["rooms"].as_array().unwrap().len(), 0);

    let toggled = host
        .app
        .dispatch("rooms.set_public", json!({ "public": true }))
        .await
        .unwrap();
    assert_eq!(toggled["public"], true);

    let open = guest
        .app
        .dispatch("rooms.open_list", json!(null))
        .await
        .unwrap();
    let list = open["rooms"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["host_id"], "101");
    assert_eq!(list[0]["title"], "Night Mix");
    assert_eq!(list[0]["host_name"], "Host");

    let joined = guest
        .app
        .dispatch("rooms.join_open", json!({ "host_id": "101" }))
        .await
        .unwrap();
    assert_eq!(joined["code"], code);
    assert_eq!(joined["role"], "guest");
    assert_eq!(joined["members"].as_array().unwrap().len(), 2);

    let moved = host
        .app
        .dispatch("rooms.set_public", json!({ "public": false }))
        .await
        .unwrap();
    let next_code = moved["code"].as_str().unwrap().to_owned();
    assert_ne!(next_code, code);
    assert_eq!(moved["public"], false);

    until("guest follows rotated code", || {
        guest.slice(STATE_KEY)["code"] == next_code
    })
    .await;
    assert_eq!(guest.slice(STATE_KEY)["public"], false);
}

#[tokio::test]
async fn empty_long_poll_and_calibration_ticks_do_not_mutate_slices() {
    let gate = PollGate::closed();
    let server_clock = WallClock::held(1_700_000_000_000);
    let host_clock = WallClock::held(1_700_000_000_000);
    let state = RoomsBackendState {
        clock: server_clock.clone(),
        poll_gate: Some(gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let mut timing = fast_timing();
    timing.clock_refresh = Duration::from_secs(60);
    let host = client_with_timing(&server, "tok-host", host_clock.clone(), timing).await;

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    gate.wait_entered().await;
    let state_v = host.slice_version(STATE_KEY);
    let sync_v = host.slice_version(SYNC_KEY);
    let chat_v = host.slice_version(CHAT_KEY);

    server_clock.advance(5_000);
    gate.release_one();
    gate.wait_entered().await;
    assert_eq!(host.slice_version(STATE_KEY), state_v);
    assert_eq!(host.slice_version(SYNC_KEY), sync_v);
    assert_eq!(host.slice_version(CHAT_KEY), chat_v);

    let peeks_before = server
        .hits()
        .into_iter()
        .filter(|h| h.method == "GET" && h.path == format!("/rooms/{code}?follow=true"))
        .count();
    host_clock.advance(65_000);
    server_clock.advance(65_025);
    gate.release_one();
    until("calibration peek runs", || {
        server
            .hits()
            .into_iter()
            .filter(|h| h.method == "GET" && h.path == format!("/rooms/{code}?follow=true"))
            .count()
            > peeks_before
    })
    .await;
    gate.wait_entered().await;

    assert_eq!(host.slice_version(STATE_KEY), state_v);
    assert_eq!(host.slice_version(SYNC_KEY), sync_v);
    assert_eq!(host.slice_version(CHAT_KEY), chat_v);
    gate.release_one();
}

#[tokio::test]
async fn invite_link_event_joins_room_and_ignores_chat_invite() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    guest
        .app
        .dispatch(
            "link.incoming",
            json!({ "text": "scd://invite?token=abcdefghijklmnopqrstuv" }),
        )
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["phase"], "idle");
    assert_eq!(guest.slice(STATE_KEY)["error"], json!(null));

    guest
        .app
        .dispatch(
            "link.incoming",
            json!({ "text": format!("scd://invite?token={code}") }),
        )
        .await
        .unwrap();

    until("guest joined via invite link", || {
        guest.slice(STATE_KEY)["phase"] == "live" && guest.slice(STATE_KEY)["code"] == code
    })
    .await;
}

#[tokio::test]
async fn errors_backoff_and_reconnect() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    let bad = guest
        .app
        .dispatch("rooms.join", json!({ "code": "000000" }))
        .await
        .unwrap_err();
    assert_eq!(bad.code, "invalid_code");
    assert_eq!(guest.slice(STATE_KEY)["error"], "invalid_code");

    let missing = guest
        .app
        .dispatch("rooms.join", json!({ "code": "P4R8TW" }))
        .await
        .unwrap_err();
    assert_eq!(missing.code, "not_found");

    let closed = guest
        .app
        .dispatch("rooms.join_open", json!({ "host_id": "999" }))
        .await
        .unwrap_err();
    assert_eq!(closed.code, "closed");
    assert_eq!(guest.slice(OPEN_KEY)["error"], "closed");

    let created = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    let code = created["code"].as_str().unwrap().to_owned();

    {
        let mut guard = server.state.lock().unwrap();
        guard.rooms.get_mut(&code).unwrap().capacity = 1;
    }
    let full = guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap_err();
    assert_eq!(full.code, "full");

    {
        let mut guard = server.state.lock().unwrap();
        let room = guard.rooms.get_mut(&code).unwrap();
        room.capacity = 10;
        room.banned.push("102".into());
    }
    let banned = guest
        .app
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap_err();
    assert_eq!(banned.code, "banned");

    {
        let mut guard = server.state.lock().unwrap();
        guard.fail_polls = 2;
        guard.fail_status = 503;
    }
    server.wake();
    until("host enters reconnecting", || {
        host.slice(STATE_KEY)["phase"] == "reconnecting"
    })
    .await;
    until("host recovers to live", || {
        host.slice(STATE_KEY)["phase"] == "live"
    })
    .await;
}
