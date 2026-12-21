use std::sync::Arc;

use sc_app::Request;
use sc_chat::api::wire::b64;
use sc_chat::crypto::{Ck, MessageAt, open_message};
use sc_chat::envelope::{self, Content};
use sc_chat::testkit::{START_MS, Step};
use sc_chat::{ConvId, MessageClass};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use crate::common::server::RoomsServer;
use crate::helpers::{room_summary, until_slice};
use crate::support::{CK, RoomChatRig, WAIT};

pub async fn open_room_chat(
    rig: &RoomChatRig,
    room_conv: ConvId,
    code: &'static str,
) -> (watch::Receiver<bool>, String) {
    let room_chat_path = format!("/chat/rooms/{code}/chat");
    let chat_for_room = rig.chat.clone();
    rig.chat_server.on(
        "GET",
        &room_chat_path,
        Step::Run(
            Box::new(move || {
                let core = chat_for_room.runtime().core().unwrap();
                core.store
                    .put_conversations(&[room_summary(room_conv, code)])
                    .unwrap();
                core.store
                    .put_ck(room_conv, 1, &Ck::from_bytes(CK))
                    .unwrap();
            }),
            Box::new(Step::Json(
                200,
                json!({"conversation_id": room_conv, "from_seq": 0}),
            )),
        ),
    );
    let mut room_view = sc_chat::testkit::fixtures::view(room_conv, 0);
    room_view["kind"] = json!("room");
    room_view["room_code"] = json!(code);
    rig.chat_server.json(
        "GET",
        &format!("/chat/conversations/{room_conv}/messages"),
        json!({"messages": [], "more": false, "key_epoch": 1}),
    );
    rig.chat_server.json(
        "GET",
        &format!("/chat/conversations/{room_conv}"),
        room_view,
    );
    let (meta_tx, meta_rx) = watch::channel(false);
    let msg_path = format!("/chat/conversations/{room_conv}/messages");
    rig.chat_server.on(
        "POST",
        &msg_path,
        Step::Run(
            Box::new(move || {
                meta_tx.send_replace(true);
            }),
            Box::new(Step::Json(
                200,
                json!({"seq": 1, "ts": START_MS, "expires_at": null}),
            )),
        ),
    );

    rig.rooms
        .create(Some(false), Some("Chill".into()))
        .await
        .unwrap();
    until_slice(&rig.app, "rooms.chat", "room chat opened", |c: &Value| {
        c["conversation_id"] == json!(room_conv) && c["link"] == "open"
    })
    .await;

    let key = format!("chat_backdrop:{room_conv}");
    until_slice(
        &rig.app,
        &key,
        "room backdrop slice published",
        |b: &Value| b["hidden"] == false && b["preparing"] == false,
    )
    .await;
    (meta_rx, msg_path)
}

pub fn script_backdrop_put(
    rig: &RoomChatRig,
    rooms_server: &RoomsServer,
    code: &'static str,
    media_id: Uuid,
    star_host: bool,
) -> String {
    let settings_path = format!("/chat/rooms/{code}/settings");
    let rooms_state = Arc::clone(&rooms_server.state);
    let rooms_notify = Arc::clone(&rooms_server.notify);
    rig.chat_server.on(
        "PUT",
        &settings_path,
        Step::Run(
            Box::new(move || {
                let mut guard = rooms_state.lock().unwrap();
                if let Some(room) = guard.rooms.get_mut(code) {
                    if star_host {
                        room.star_host = true;
                    }
                    room.backdrop = Some(json!({"kind": "image", "mediaId": media_id}));
                    room.version += 1;
                }
                drop(guard);
                rooms_notify.notify_waiters();
            }),
            Box::new(Step::Json(200, json!({"ok": true}))),
        ),
    );
    settings_path
}

pub async fn check_meta_and_image(
    rig: &RoomChatRig,
    room_conv: ConvId,
    media_id: Uuid,
    meta_rx: &mut watch::Receiver<bool>,
    msg_path: &str,
) {
    tokio::time::timeout_at(Instant::now() + WAIT, meta_rx.wait_for(|done| *done))
        .await
        .expect("room meta message posted")
        .unwrap();
    let posted = &rig.chat_server.calls_to("POST", msg_path)[0].body;
    assert_eq!(posted["class"], "meta");
    let raw_meta = b64::decode(posted["body"].as_str().unwrap()).unwrap();
    let client_id: Uuid = serde_json::from_value(posted["client_id"].clone()).unwrap();
    let opened_env = open_message(
        &Ck::from_bytes(CK),
        &MessageAt {
            conversation_id: room_conv,
            epoch: 1,
            sender_device: sc_chat::testkit::DEVICE,
            client_id,
            class: MessageClass::Meta,
        },
        &raw_meta,
    )
    .unwrap();
    let Content::Meta(meta) = envelope::decode(&opened_env).unwrap() else {
        panic!("expected Content::Meta");
    };
    assert_eq!(
        meta.avatar.as_ref().map(|a| a.media_id.as_str()),
        Some(media_id.to_string().as_str())
    );
    rig.chat
        .runtime()
        .core()
        .unwrap()
        .store
        .put_group_meta(room_conv, &meta)
        .unwrap();

    let img_resp = rig
        .app
        .serve(
            "chatmedia",
            Request {
                path: format!("{media_id}/image"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(img_resp.status, 200);
    let content_type = img_resp
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str());
    assert!(content_type.unwrap().starts_with("image/"));
}
