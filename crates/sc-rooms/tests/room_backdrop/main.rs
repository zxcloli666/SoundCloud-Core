#[path = "../common/mod.rs"]
mod common;
mod helpers;
mod origin;
mod parity;
mod ports;
mod steps;
mod support;

use sc_chat::ConversationKind;
use sc_chat::media::prepare_backdrop;
use sc_chat::testkit::fixtures::summary;
use sc_chat::testkit::{START_MS, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use common::server::RoomsServer;
use helpers::{committed, png, until_absent, until_slice};
use origin::Bucket;
use steps::{check_meta_and_image, open_room_chat, script_backdrop_put};
use support::RoomChatRig;

const ROOM_CONV: Uuid = Uuid::from_u128(0x9001);
const SRC_CONV: Uuid = Uuid::from_u128(0x9002);
const SRC_MEDIA: Uuid = Uuid::from_u128(0x9003);
const PICKED_IMG: Uuid = Uuid::from_u128(0x9004);
const STORED_IMG: Uuid = Uuid::from_u128(0x9005);
const STOPPED_IMG: Uuid = Uuid::from_u128(0x9006);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn room_backdrops_pick_stored_stop_report_hide_and_cooldown() {
    let bucket = Bucket::start().await;
    let rooms_server = RoomsServer::start().await;

    let mut src_summary = summary(SRC_CONV, 1);
    src_summary.kind = ConversationKind::Direct;
    let prepared = prepare_backdrop(&png()).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = SRC_MEDIA.to_string();
    bucket.put(SRC_MEDIA, prepared.image.clone());

    let rig = RoomChatRig::start(&rooms_server, bucket.base.clone(), vec![src_summary]).await;
    {
        let core = rig.chat.runtime().core().unwrap();
        let meta = sc_chat::ConversationMeta {
            title: String::new(),
            description: String::new(),
            avatar: None,
            backdrop: Some(attachment),
        };
        core.store.put_group_meta(SRC_CONV, &meta).unwrap();
    }

    let code = "K7M2QX";
    let (mut meta_rx, msg_path) = open_room_chat(&rig, ROOM_CONV, code).await;
    let key = format!("chat_backdrop:{ROOM_CONV}");

    let wall = rig.dir.path().join("room-wall.png");
    std::fs::write(&wall, png()).unwrap();
    rig.picks.next(vec![wall]);
    rig.chat_server
        .json("POST", "/chat/media/reserve", bucket.reserved(PICKED_IMG));
    rig.chat_server.json(
        "POST",
        &format!("/chat/media/{PICKED_IMG}/commit"),
        committed(PICKED_IMG),
    );
    let settings_path = script_backdrop_put(&rig, &rooms_server, code, PICKED_IMG, true);

    let picked = rig
        .app
        .dispatch("rooms.backdrop_pick", Value::Null)
        .await
        .unwrap();
    assert!(!picked.is_null());
    let filter = rig.picks.asked()[0].filter.clone().unwrap();
    assert_eq!(filter.extensions, vec!["png", "jpg", "jpeg", "webp"]);

    let shown: Value = until_slice(&rig.app, &key, "room image backdrop synced", |b: &Value| {
        b["media_id"] == json!(PICKED_IMG) && b["upload"].is_null()
    })
    .await;
    assert_eq!(shown["src"], format!("/m/chatmedia/{PICKED_IMG}/image"));
    assert_eq!(shown["by"], "101");
    let put_body = &rig.chat_server.calls_to("PUT", &settings_path)[0].body;
    assert_eq!(put_body["backdrop"]["kind"], "image");
    assert_eq!(put_body["backdrop"]["media_id"], PICKED_IMG.to_string());

    check_meta_and_image(&rig, ROOM_CONV, PICKED_IMG, &mut meta_rx, &msg_path).await;

    rig.app
        .dispatch(
            "chat.backdrop_hide",
            json!({"conv": ROOM_CONV, "hidden": true}),
        )
        .await
        .unwrap();
    until_slice(&rig.app, &key, "room backdrop hidden", |b: &Value| {
        b["hidden"] == true
    })
    .await;
    let saved: Value = serde_json::from_slice(
        &std::fs::read(rig.dir.path().join("chat").join("backdrop.json")).unwrap(),
    )
    .unwrap();
    assert!(saved["hidden"][format!("{ROOM_CONV}:{PICKED_IMG}")].is_number());

    rig.chat_server
        .json("POST", "/chat/media/reserve", bucket.reserved(STORED_IMG));
    rig.chat_server.json(
        "POST",
        &format!("/chat/media/{STORED_IMG}/commit"),
        committed(STORED_IMG),
    );
    script_backdrop_put(&rig, &rooms_server, code, STORED_IMG, false);
    rig.chat_server.json(
        "POST",
        &format!("/chat/conversations/{ROOM_CONV}/messages"),
        json!({"seq": 2, "ts": START_MS + 1_000, "expires_at": null}),
    );
    let stored_up = rig
        .app
        .dispatch(
            "rooms.backdrop_stored",
            json!({"source": SRC_CONV, "media_id": SRC_MEDIA}),
        )
        .await
        .unwrap();
    assert!(!stored_up.is_null());
    until_slice(
        &rig.app,
        &key,
        "stored room backdrop synced",
        |b: &Value| b["media_id"] == json!(STORED_IMG) && b["upload"].is_null(),
    )
    .await;

    let stop_wall = rig.dir.path().join("stop-room.png");
    std::fs::write(&stop_wall, png()).unwrap();
    rig.picks.next(vec![stop_wall]);
    rig.chat_server
        .json("POST", "/chat/media/reserve", bucket.reserved(STOPPED_IMG));
    bucket.hold();
    let held = rig
        .app
        .dispatch("rooms.backdrop_pick", Value::Null)
        .await
        .unwrap();
    until_slice(&rig.app, &key, "room upload held", |b: &Value| {
        b["upload"] == held
    })
    .await;
    rig.app
        .dispatch("rooms.backdrop_stop", Value::Null)
        .await
        .unwrap();
    bucket.release();
    until_slice(&rig.app, &key, "room upload stopped", |b: &Value| {
        b["upload"].is_null() && b["preparing"] == false
    })
    .await;

    rig.chat_server.json(
        "POST",
        "/chat/reports",
        json!({"id": Uuid::new_v4(), "state": "open"}),
    );
    rig.app
        .dispatch(
            "rooms.backdrop_report",
            json!({"media_id": STORED_IMG, "reason": "spam", "comment": "  bad  "}),
        )
        .await
        .unwrap();
    let rep = &rig.chat_server.calls_to("POST", "/chat/reports")[0].body;
    assert_eq!(rep["conversation_id"], json!(ROOM_CONV));
    assert_eq!(rep["kind"], "backdrop");
    assert_eq!(rep["media_id"], json!(STORED_IMG));
    assert_eq!(rep["comment"], "bad");

    rig.chat_server.on(
        "POST",
        "/chat/reports",
        Step::Json(
            404,
            json!({"error": "chat_media_missing", "ids": [STORED_IMG]}),
        ),
    );
    let gone = rig
        .app
        .dispatch(
            "rooms.backdrop_report",
            json!({"media_id": STORED_IMG, "reason": "spam"}),
        )
        .await
        .unwrap_err();
    assert_eq!(gone.code, "media_missing");

    let until = START_MS + 60_000;
    rig.chat_server.on(
        "PUT",
        &settings_path,
        Step::Json(
            429,
            json!({"error": "chat_backdrop_cooldown", "until": until}),
        ),
    );
    let cooled = rig
        .app
        .dispatch("rooms.set_backdrop", json!({"preset": "dusk"}))
        .await
        .unwrap_err();
    assert_eq!(cooled.code, "backdrop_cooldown");
    until_slice(&rig.app, &key, "room cooldown shown", |b: &Value| {
        b["limited_until"] == until
    })
    .await;

    rig.rooms.leave().await;
    until_absent(&rig.app, &key, "room backdrop cleared on leave").await;
}
