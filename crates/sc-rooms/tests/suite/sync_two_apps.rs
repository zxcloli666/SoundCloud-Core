use crate::common;

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_app::Change;
use sc_player::Player;
use sc_rooms::clock::WallClock;
use sc_rooms::{NOTICE_EVENT, STATE_KEY, SYNC_KEY};
use serde_json::json;

use common::http::PollGate;
use common::server::{RoomsBackendState, RoomsServer};
use common::{client, client_with_timing, fast_timing, track, until};

#[tokio::test]
async fn host_barrier_waits_for_ready_then_plays_seeks_and_switches_track() {
    let ready_gate = PollGate::closed();
    let state = RoomsBackendState {
        ready_gate: Some(ready_gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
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
        .dispatch("rooms.join", json!({ "code": code }))
        .await
        .unwrap();
    until("host sees guest online", || {
        host.slice(STATE_KEY)["online_count"] == 2
    })
    .await;

    let t1 = track(1, 8.0);
    let t2 = track(2, 8.0);
    host.player.play(t1.clone(), Some(vec![t1, t2]), None);
    ready_gate.wait_entered().await;
    until("host waits at barrier for guest", || {
        host.slice(SYNC_KEY)["status"] == "waiting" && host.slice(SYNC_KEY)["waiting_for"] == 1
    })
    .await;
    assert!(!host.engine.is_playing());

    server.state.lock().unwrap().ready_gate = None;
    ready_gate.release_one();

    until("both play track 1", || {
        host.playing_file(1)
            && guest.playing_file(1)
            && host.engine.is_playing()
            && guest.engine.is_playing()
    })
    .await;
    assert!(server.count("PUT", &format!("/rooms/{code}/ready")) >= 1);
    assert!(server.count("PUT", &format!("/rooms/{code}/playback")) >= 2);

    let mut guest_bus = guest.app.store().bus().subscribe();
    guest.player.pause();
    assert!(guest.player.now().playing);
    let notice = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(Change::Event(event)) = guest_bus.recv().await
                && &*event.name == NOTICE_EVENT
                && event.payload["kind"]["kind"] == "host_leads"
            {
                return event.payload;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(notice["kind"]["host"], "Host");

    host.player.pause();
    until("guest follows pause", || !guest.player.now().playing).await;
    host.player.seek(3.0);
    until("guest aligns paused seek", || {
        (guest.player.position() - 3.0).abs() < 0.35
    })
    .await;
    host.player.resume();
    until("guest resumes", || guest.player.now().playing).await;
    host.player.next();
    until("guest switches to track 2", || {
        host.playing_file(2) && guest.playing_file(2)
    })
    .await;
}

#[tokio::test]
async fn host_barrier_timeout_and_pause_while_gated() {
    let ready_gate = PollGate::closed();
    let state = RoomsBackendState {
        ready_gate: Some(ready_gate.clone()),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let mut host_timing = fast_timing();
    host_timing.barrier_timeout = Duration::from_millis(120);
    let host = client_with_timing(&server, "tok-host", WallClock::System, host_timing).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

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
    until("host sees guest", || {
        host.slice(STATE_KEY)["online_count"] == 2
    })
    .await;

    let t1 = track(1, 8.0);
    host.player.play(t1.clone(), Some(vec![t1]), None);
    ready_gate.wait_entered().await;
    until("host releases after barrier timeout", || {
        host.playing_file(1) && host.engine.is_playing()
    })
    .await;
    ready_gate.release_one();

    let pause_gate = PollGate::closed();
    server.state.lock().unwrap().ready_gate = Some(pause_gate.clone());
    let mut long_timing = fast_timing();
    long_timing.barrier_timeout = Duration::from_secs(10);
    let host2 = client_with_timing(&server, "tok-other", WallClock::System, long_timing).await;
    let c2 = host2
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("rooms.join", json!({ "code": c2["code"] }))
        .await
        .unwrap();
    until("host2 sees guest", || {
        host2.slice(STATE_KEY)["online_count"] == 2
    })
    .await;
    let t2 = track(2, 8.0);
    host2.player.play(t2.clone(), Some(vec![t2]), None);
    pause_gate.wait_entered().await;
    until("host2 waiting", || {
        host2.slice(SYNC_KEY)["status"] == "waiting"
    })
    .await;
    host2.player.pause();
    until("host2 exits gate immediately on pause", || {
        host2.playing_file(2) && !host2.player.now().playing
    })
    .await;
    pause_gate.release_one();
}

#[tokio::test]
async fn clock_offset_deadband_no_writes_pitch_preserved_nudge_and_hard_align() {
    let base_ms = 1_700_000_000_000i64;
    let server_clock = WallClock::held(base_ms + 2_000);
    let state = RoomsBackendState {
        clock: server_clock.clone(),
        ..RoomsBackendState::default()
    };
    let server = RoomsServer::start_with(state).await;
    let host_player: Arc<Mutex<Option<Player>>> = Arc::new(Mutex::new(None));
    let host_clock = {
        let host_player = host_player.clone();
        WallClock::custom(move || {
            let pos_ms = host_player
                .lock()
                .unwrap()
                .as_ref()
                .map_or(0, |p| (p.position() * 1000.0).round() as i64);
            base_ms + pos_ms
        })
    };
    let drift_ms = Arc::new(AtomicI64::new(0));
    let guest_player: Arc<Mutex<Option<Player>>> = Arc::new(Mutex::new(None));
    let guest_clock = {
        let drift_ms = drift_ms.clone();
        let guest_player = guest_player.clone();
        WallClock::custom(move || {
            let pos_ms = guest_player
                .lock()
                .unwrap()
                .as_ref()
                .map_or(0, |p| (p.position() * 1000.0).round() as i64);
            base_ms + pos_ms + drift_ms.load(Ordering::SeqCst)
        })
    };
    let mut timing = fast_timing();
    timing.start_lead_ms = 0;
    let host = client_with_timing(&server, "tok-host", host_clock.clone(), timing.clone()).await;
    let guest = client_with_timing(&server, "tok-guest", guest_clock.clone(), timing).await;
    *host_player.lock().unwrap() = Some(host.player.clone());
    *guest_player.lock().unwrap() = Some(guest.player.clone());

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

    until("guest calibrates +2000ms offset", || {
        (guest.rooms.sync_stats().clock_offset_ms - 2_000).abs() <= 50
    })
    .await;

    let t1 = track(1, 20.0);
    host.player.play(t1.clone(), Some(vec![t1]), None);
    until("guest plays track 1 and settles in sync", || {
        guest.playing_file(1)
            && guest.engine.is_playing()
            && guest.slice(SYNC_KEY)["status"] == "synced"
    })
    .await;

    let sync_v = guest.slice_version(SYNC_KEY);
    let state_v = guest.slice_version(STATE_KEY);
    drift_ms.store(200, Ordering::SeqCst);
    until("in-deadband drift sampled without nudge", || {
        let d = guest.rooms.sync_stats().drift_ms;
        (150..350).contains(&d)
    })
    .await;
    assert!(!guest.rooms.sync_stats().nudging);
    assert_eq!(guest.slice_version(SYNC_KEY), sync_v);
    assert_eq!(guest.slice_version(STATE_KEY), state_v);

    drift_ms.store(600, Ordering::SeqCst);
    until("guest engages pitch-preserving rate nudge", || {
        guest.rooms.sync_stats().nudging
            && (guest.engine.pitch_ratio() - (1.0 / 1.02)).abs() < 0.005
    })
    .await;
    assert_eq!(guest.player.now().rate, 1.0);

    let before_pos = guest.player.position();
    drift_ms.store(2_500, Ordering::SeqCst);
    until("guest hard aligns large drift", || {
        guest.player.position() > before_pos + 1.5
    })
    .await;
    assert_eq!(guest.player.now().rate, 1.0);
    *host_player.lock().unwrap() = None;
    *guest_player.lock().unwrap() = None;
}
