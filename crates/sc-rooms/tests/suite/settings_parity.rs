use crate::common;

use std::time::Duration;

use sc_rooms::STATE_KEY;
use sc_rooms::clock::WallClock;
use sc_settings::SLICE_KEY as SETTINGS_KEY;
use serde_json::json;

use common::server::{RoomsBackendState, RoomsServer};
use common::{client, track, until};

#[tokio::test]
async fn room_access_setting_controls_default_visibility_when_creating_a_room() {
    let server = RoomsServer::start().await;
    let host = client(&server, "tok-host", WallClock::System).await;
    assert_eq!(host.slice(SETTINGS_KEY)["room_access"], "private");

    let private_room = host.app.dispatch("rooms.create", json!({})).await.unwrap();
    assert_eq!(private_room["public"], false);
    assert_eq!(host.slice(STATE_KEY)["public"], false);
    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();

    host.app
        .dispatch("settings.patch", json!({ "room_access": "public" }))
        .await
        .unwrap();
    assert_eq!(host.slice(SETTINGS_KEY)["room_access"], "public");

    let public_room = host.app.dispatch("rooms.create", json!({})).await.unwrap();
    assert_eq!(public_room["public"], true);
    assert_eq!(host.slice(STATE_KEY)["public"], true);
    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();

    let overridden = host
        .app
        .dispatch("rooms.create", json!({ "public": false }))
        .await
        .unwrap();
    assert_eq!(overridden["public"], false);
    assert_eq!(host.slice(STATE_KEY)["public"], false);
    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();
}

#[tokio::test]
async fn room_crossfade_mine_mode_uses_personal_crossfade_over_room_crossfade() {
    let mut state = RoomsBackendState::default();
    state.track_seconds.insert(1, 7.0);
    state.track_seconds.insert(2, 8.0);
    state.track_seconds.insert(3, 7.0);
    state.track_seconds.insert(4, 8.0);
    let server = RoomsServer::start_with(state).await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    host.app
        .dispatch("settings.patch", json!({ "crossfade_sec": 0 }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("settings.patch", json!({ "crossfade_sec": 3 }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("rooms.set_crossfade", json!({ "mode": "mine" }))
        .await
        .unwrap();
    assert_eq!(guest.slice(SETTINGS_KEY)["room_crossfade"], "mine");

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

    let t1 = track(1, 7.0);
    let t2 = track(2, 8.0);
    host.player.play(t1.clone(), Some(vec![t1, t2]), None);
    until("both play track 1 and preload track 2", || {
        host.playing_file(1)
            && host.engine.is_playing()
            && guest.playing_file(1)
            && guest.engine.is_playing()
            && guest.cache.get_cache_entry("soundcloud:tracks:2").is_some()
    })
    .await;

    host.player.seek(5.5);
    until("guest reaches near track 1 end", || {
        guest.engine.position() >= 4.5
    })
    .await;
    host.player.next();

    until("guest switches to track 2 with personal crossfade", || {
        guest.playing_file(2) && guest.engine.is_crossfading()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert!(
        guest.engine.is_crossfading(),
        "personal 3s crossfade ended too early in mine mode"
    );

    host.app
        .dispatch("settings.patch", json!({ "crossfade_sec": 3 }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("settings.patch", json!({ "crossfade_sec": 0 }))
        .await
        .unwrap();

    let t3 = track(3, 7.0);
    let t4 = track(4, 8.0);
    host.player.play(t3.clone(), Some(vec![t3, t4]), None);
    until("both play track 3 and preload track 4", || {
        host.playing_file(3)
            && host.engine.is_playing()
            && host.cache.get_cache_entry("soundcloud:tracks:4").is_some()
            && guest.playing_file(3)
            && guest.engine.is_playing()
            && guest.cache.get_cache_entry("soundcloud:tracks:4").is_some()
    })
    .await;

    host.player.seek(3.0);
    until("guest switches to track 4 while host crossfades", || {
        host.playing_file(4) && guest.playing_file(4)
    })
    .await;
    until("guest finishes short cut without 3s room crossfade", || {
        !guest.engine.is_crossfading()
    })
    .await;
    assert!(host.engine.is_crossfading());
}
