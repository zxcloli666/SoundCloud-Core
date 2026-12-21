use crate::common;

use sc_player::QUEUE_KEY;
use sc_rooms::clock::WallClock;
use sc_rooms::{CHAT_KEY, STATE_KEY};
use sc_settings::SLICE_KEY as SETTINGS_KEY;
use serde_json::json;

use common::server::{RoomsBackendState, RoomsServer};
use common::{client, track, until};

#[tokio::test]
async fn guest_crossfade_survives_barrier_suggestions_and_handoff() {
    let mut state = RoomsBackendState::default();
    state.track_seconds.insert(1, 7.0);
    state.track_seconds.insert(2, 8.0);
    let server = RoomsServer::start_with(state).await;
    let host = client(&server, "tok-host", WallClock::System).await;
    let guest = client(&server, "tok-guest", WallClock::System).await;

    host.app
        .dispatch("settings.patch", json!({ "crossfade_sec": 3 }))
        .await
        .unwrap();
    guest
        .app
        .dispatch("rooms.set_crossfade", json!({ "mode": "room" }))
        .await
        .unwrap();
    assert_eq!(guest.slice(SETTINGS_KEY)["room_crossfade"], "room");

    let t3 = track(3, 8.0);
    guest.player.play(t3.clone(), Some(vec![t3]), None);
    until("guest loads personal track 3", || guest.playing_file(3)).await;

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
            && host.cache.get_cache_entry("soundcloud:tracks:2").is_some()
            && guest.playing_file(1)
            && guest.engine.is_playing()
            && guest.cache.get_cache_entry("soundcloud:tracks:2").is_some()
    })
    .await;
    host.player.seek(3.0);
    until(
        "guest crossfades smoothly to track 2 through barrier",
        || guest.playing_file(2) && guest.engine.is_crossfading(),
    )
    .await;

    let denied = guest
        .app
        .dispatch(
            "rooms.queue_suggestion",
            json!({ "urn": "soundcloud:tracks:3" }),
        )
        .await
        .unwrap_err();
    assert_eq!(denied.code, "unavailable");

    host.app
        .dispatch(
            "rooms.queue_suggestion",
            json!({ "urn": "soundcloud:tracks:3" }),
        )
        .await
        .unwrap();
    assert!(
        host.slice(QUEUE_KEY)["tracks"]
            .as_array()
            .unwrap()
            .contains(&json!("soundcloud:tracks:3"))
    );

    host.app.dispatch("rooms.leave", json!(null)).await.unwrap();
    until("guest promoted to host", || {
        guest.slice(STATE_KEY)["role"] == "host" && guest.slice(CHAT_KEY)["handoff"]["mine"] == true
    })
    .await;

    guest
        .app
        .dispatch("rooms.leave", json!(null))
        .await
        .unwrap();
    assert_eq!(guest.slice(STATE_KEY)["phase"], "idle");
    assert_eq!(guest.slice(QUEUE_KEY)["tracks"][0], "soundcloud:tracks:3");
}
