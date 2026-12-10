use crate::common;

use std::time::Duration;

use sc_rooms::clock::WallClock;
use sc_rooms::{RoomError, RoomPhase, RoomRole};

use common::http::PollGate;
use common::server::{RoomsBackendState, RoomsServer};
use common::{client, client_with_timing, fast_timing, until};

#[tokio::test]
async fn create_during_slow_profile_load_waits_and_gets_host() {
    let me_gate = PollGate::closed();
    let state = RoomsBackendState {
        me_gate: Some(me_gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let host = client(&server, "", WallClock::System).await;

    host.auth.set_session("tok-host").await.unwrap();
    assert!(host.auth.session().user.is_none());
    me_gate.wait_entered().await;

    let rooms = host.rooms.clone();
    let create =
        tokio::spawn(async move { rooms.create(Some(false), Some("Slow Profile".into())).await });

    until("room enters connecting while waiting for /me", || {
        host.rooms.state().phase == RoomPhase::Connecting
    })
    .await;
    assert_eq!(server.count("POST", "/rooms"), 0);

    me_gate.release_one();

    let created = create.await.unwrap().unwrap();
    assert_eq!(created.phase, RoomPhase::Live);
    assert_eq!(created.role, Some(RoomRole::Host));
    assert_eq!(created.self_id.as_deref(), Some("101"));
    assert_eq!(created.members.len(), 1);
    assert_eq!(created.members[0].name, "Host");
}

#[tokio::test]
async fn create_fails_with_not_ready_when_profile_load_times_out() {
    let me_gate = PollGate::closed();
    let state = RoomsBackendState {
        me_gate: Some(me_gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let mut timing = fast_timing();
    timing.profile_timeout = Duration::from_millis(120);
    let host = client_with_timing(&server, "", WallClock::System, timing).await;

    host.auth.set_session("tok-host").await.unwrap();
    me_gate.wait_entered().await;

    let err = host.rooms.create(Some(false), None).await.unwrap_err();
    assert_eq!(err, RoomError::NotReady);
    assert_eq!(host.rooms.state().phase, RoomPhase::Idle);
    assert_eq!(host.rooms.state().role, None);
    assert_eq!(host.rooms.state().error, Some(RoomError::NotReady));
    assert_eq!(server.count("POST", "/rooms"), 0);

    me_gate.release_one();
}
