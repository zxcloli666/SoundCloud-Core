use std::time::Duration;

use sc_app::Change;
use sc_chat::testkit::Step;
use sc_rooms::NOTICE_EVENT;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::common::server::RoomsServer;
use crate::origin::Bucket;
use crate::steps::open_room_chat;
use crate::support::RoomChatRig;

const ROOM_CONV_MOD: Uuid = Uuid::from_u128(0x9101);
const ROOM_CONV_SET: Uuid = Uuid::from_u128(0x9102);
const ROOM_CONV_SUG: Uuid = Uuid::from_u128(0x9103);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn room_preview_fetches_metadata_and_handles_invalid_or_missing_codes() {
    let bucket = Bucket::start().await;
    let rooms_server = RoomsServer::start().await;
    let rig = RoomChatRig::start(&rooms_server, bucket.base.clone(), Vec::new()).await;

    let bad = rig
        .app
        .dispatch("rooms.preview", json!({ "code": "bad" }))
        .await
        .unwrap_err();
    assert_eq!(bad.code, "invalid_code");

    rig.chat_server.json(
        "GET",
        "/chat/rooms/K7M2QX/preview",
        json!({
            "code": "K7M2QX",
            "title": "Midnight Radio",
            "host": {
                "id": "101",
                "name": "Host",
                "avatar_url": "https://i1.sndcdn.com/host.jpg"
            },
            "track": {
                "urn": "soundcloud:tracks:77",
                "title": "Nightcall",
                "artist": "Kavinsky",
                "artwork_url": "https://i1.sndcdn.com/art.jpg",
                "duration_ms": 258_000
            },
            "listeners": 6,
            "capacity": 20,
            "public": true,
            "alive": true,
            "star_host": true,
            "cover": { "url": "https://i1.sndcdn.com/room.jpg", "accent": 4 },
            "backdrop": null
        }),
    );

    let preview = rig
        .app
        .dispatch("rooms.preview", json!({ "code": "k7m2qx" }))
        .await
        .unwrap();
    assert_eq!(preview["code"], "K7M2QX");
    assert_eq!(preview["title"], "Midnight Radio");
    assert_eq!(preview["host"]["id"], "101");
    assert_eq!(preview["host"]["name"], "Host");
    assert_eq!(preview["track"]["urn"], "soundcloud:tracks:77");
    assert_eq!(preview["track"]["title"], "Nightcall");
    assert_eq!(preview["listeners"], 6);
    assert_eq!(preview["capacity"], 20);
    assert_eq!(preview["cover"]["url"], "https://i1.sndcdn.com/room.jpg");
    assert_eq!(preview["cover"]["accent"], 4);
    assert_eq!(preview["alive"], true);
    assert_eq!(
        rig.chat_server
            .calls_to("GET", "/chat/rooms/K7M2QX/preview")
            .len(),
        1
    );

    rig.chat_server.on(
        "GET",
        "/chat/rooms/ZZZZ99/preview",
        Step::Json(404, json!({ "error": "not_found" })),
    );
    let missing = rig
        .app
        .dispatch("rooms.preview", json!({ "code": "ZZZZ99" }))
        .await
        .unwrap_err();
    assert_eq!(missing.code, "not_found");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn room_moderation_rpcs_hit_expected_routes_and_bodies() {
    let bucket = Bucket::start().await;
    let rooms_server = RoomsServer::start().await;
    let rig = RoomChatRig::start(&rooms_server, bucket.base.clone(), Vec::new()).await;

    let code = "K7M2QX";
    let _ = open_room_chat(&rig, ROOM_CONV_MOD, code).await;

    let kick_path = format!("/chat/rooms/{code}/members/202");
    let ban_path = format!("/chat/rooms/{code}/members/203");
    let mute_path = format!("/chat/rooms/{code}/members/204/mute");
    let mod_path = format!("/chat/rooms/{code}/moderators/205");

    rig.chat_server
        .on("DELETE", &kick_path, Step::Empty(204, Vec::new()));
    rig.chat_server
        .on("DELETE", &ban_path, Step::Empty(204, Vec::new()));
    rig.chat_server
        .on("PUT", &mute_path, Step::Empty(204, Vec::new()));
    rig.chat_server
        .on("PUT", &mod_path, Step::Empty(204, Vec::new()));
    rig.chat_server
        .on("PUT", &mod_path, Step::Empty(204, Vec::new()));

    rig.app
        .dispatch("rooms.kick", json!({ "user_id": "202" }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.ban", json!({ "user_id": "203" }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.mute", json!({ "user_id": "204", "seconds": 300 }))
        .await
        .unwrap();
    rig.app
        .dispatch(
            "rooms.set_moderator",
            json!({ "user_id": "205", "on": true }),
        )
        .await
        .unwrap();
    rig.app
        .dispatch(
            "rooms.set_moderator",
            json!({ "user_id": "205", "on": false }),
        )
        .await
        .unwrap();

    let kick = &rig.chat_server.calls_to("DELETE", &kick_path)[0];
    assert_eq!(kick.query, "");
    let ban = &rig.chat_server.calls_to("DELETE", &ban_path)[0];
    assert_eq!(ban.query, "ban=true");
    let mute = &rig.chat_server.calls_to("PUT", &mute_path)[0];
    assert_eq!(mute.body, json!({ "seconds": 300 }));
    let mods = rig.chat_server.calls_to("PUT", &mod_path);
    assert_eq!(mods.len(), 2);
    assert_eq!(mods[0].body, json!({ "on": true }));
    assert_eq!(mods[1].body, json!({ "on": false }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn room_settings_rpcs_patch_chat_rules_images_cover_and_title() {
    let bucket = Bucket::start().await;
    let rooms_server = RoomsServer::start().await;
    let rig = RoomChatRig::start(&rooms_server, bucket.base.clone(), Vec::new()).await;

    let code = "K7M2QX";
    let _ = open_room_chat(&rig, ROOM_CONV_SET, code).await;
    let settings_path = format!("/chat/rooms/{code}/settings");
    for _ in 0..6 {
        rig.chat_server
            .json("PUT", &settings_path, json!({ "ok": true }));
    }

    rig.app
        .dispatch("rooms.rename", json!({ "title": "  Synth Lounge  " }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.set_chat_enabled", json!({ "on": false }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.set_links", json!({ "on": false }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.set_slow_mode", json!({ "seconds": 15 }))
        .await
        .unwrap();
    rig.app
        .dispatch("rooms.set_images", json!({ "policy": "mods" }))
        .await
        .unwrap();
    rig.app
        .dispatch(
            "rooms.set_cover",
            json!({ "cover": { "url": "https://i1.sndcdn.com/cover.jpg", "accent": 2 } }),
        )
        .await
        .unwrap();

    let calls = rig.chat_server.calls_to("PUT", &settings_path);
    assert_eq!(calls.len(), 6);
    assert_eq!(calls[0].body["title"], "Synth Lounge");
    assert_eq!(calls[1].body["chat_enabled"], false);
    assert_eq!(calls[2].body["links"], false);
    assert_eq!(calls[3].body["slow_mode_s"], 15);
    assert_eq!(calls[4].body["room_images"], "mods");
    assert_eq!(
        calls[5].body["cover"],
        json!({ "url": "https://i1.sndcdn.com/cover.jpg", "accent": 2 })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn room_suggest_posts_track_embed_and_propagates_server_errors() {
    let bucket = Bucket::start().await;
    let rooms_server = RoomsServer::start().await;
    let rig = RoomChatRig::start(&rooms_server, bucket.base.clone(), Vec::new()).await;

    let code = "K7M2QX";
    let _ = open_room_chat(&rig, ROOM_CONV_SUG, code).await;
    let suggest_path = format!("/chat/rooms/{code}/suggest");
    rig.chat_server
        .on("POST", &suggest_path, Step::Empty(204, Vec::new()));
    rig.chat_server.on(
        "POST",
        &suggest_path,
        Step::Json(403, json!({ "error": "forbidden" })),
    );

    let track = json!({
        "id": 88,
        "urn": "soundcloud:tracks:88",
        "title": "Resonance",
        "duration": 212_000,
        "artwork_url": "https://i1.sndcdn.com/res.jpg",
        "user": { "id": 5, "urn": "soundcloud:users:5", "username": "HOME" }
    });
    rig.app
        .dispatch("rooms.suggest", json!({ "track": track }))
        .await
        .unwrap();

    let calls = rig.chat_server.calls_to("POST", &suggest_path);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].body["track"]["urn"], "soundcloud:tracks:88");
    assert_eq!(calls[0].body["track"]["title"], "Resonance");
    assert_eq!(calls[0].body["track"]["artist"], "HOME");
    assert_eq!(calls[0].body["track"]["duration_ms"], 212_000);
    assert_eq!(
        calls[0].body["track"]["artwork_url"],
        "https://i1.sndcdn.com/res.jpg"
    );

    let mut bus = rig.app.store().bus().subscribe();
    let err = rig
        .app
        .dispatch("rooms.suggest", json!({ "track": track }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "unavailable");

    let notice: Value = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Change::Event(ev)) = bus.recv().await
                && ev.name.as_ref() == NOTICE_EVENT
            {
                return (*ev.payload).clone();
            }
        }
    })
    .await
    .expect("expected rooms.notice error event");
    assert_eq!(
        notice["kind"],
        json!({"kind": "error", "error": "unavailable"})
    );
}
