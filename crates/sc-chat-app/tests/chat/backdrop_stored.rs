use sc_app::Request;
use sc_chat::media::prepare_image;
use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{PEER, START_MS, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::backdrop::seed;
use crate::support::{Bucket, QUOTA, Rig, committed, entry_of, id, png, post_with, said};

const STORED_SRC: Uuid = Uuid::from_u128(0xbe);
const STORED_THUMB: Uuid = Uuid::from_u128(0xbf);
const STORED_BACKDROP: Uuid = Uuid::from_u128(0xc0);
const UNKNOWN_MEDIA: Uuid = Uuid::from_u128(0xc1);
const STOPPED_BACKDROP: Uuid = Uuid::from_u128(0xc2);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stored_backdrop_applies_stops_and_reports_with_known_thumbs() {
    let bucket = Bucket::start().await;
    let rig = Rig::seeded(seed()).await;
    let conv = id(1);
    let key = format!("chat_backdrop:{conv}");
    rig.open(conv).await;

    let prepared = prepare_image(&png()).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = STORED_SRC.to_string();
    if let Some(thumb) = attachment.thumb.as_mut() {
        thumb.media_id = STORED_THUMB.to_string();
    }
    bucket.put(STORED_SRC, prepared.image.clone());
    bucket.put(STORED_THUMB, prepared.thumb);
    let mut post = said("");
    post.attachments = vec![attachment];
    rig.deliver(
        2,
        vec![entry_of(conv, 2, vec![post_with(conv, 2, PEER, post)])],
    )
    .await;

    rig.server.json(
        "GET",
        "/chat/media/usage",
        json!({"bytes": 4_096, "reserved": 0, "quota": QUOTA, "files": 2}),
    );
    rig.server.json(
        "GET",
        "/chat/media/mine",
        json!({
            "items": [
                {
                    "id": STORED_SRC,
                    "kind": "image",
                    "conversation_id": conv,
                    "thumb_id": STORED_THUMB,
                    "bytes": 2_048,
                    "status": "attached",
                    "chats": 1,
                    "created_at": START_MS,
                },
                {
                    "id": UNKNOWN_MEDIA,
                    "kind": "backdrop",
                    "conversation_id": conv,
                    "thumb_id": null,
                    "bytes": 2_048,
                    "status": "uploaded",
                    "chats": 0,
                    "created_at": START_MS - 1_000,
                }
            ],
            "next_cursor": null
        }),
    );
    rig.call("chat.storage_open", json!({})).await;
    let shelf: Value = rig
        .until("chat.storage", "storage items loaded", |s: &Value| {
            s["loading"] == false && s["items"].as_array().unwrap().len() == 2
        })
        .await;
    assert_eq!(shelf["items"][0]["known"], true);
    assert_eq!(
        shelf["items"][0]["thumb"],
        format!("/m/chatmedia/{STORED_SRC}/thumb")
    );
    assert_eq!(shelf["items"][1]["known"], false);
    assert_eq!(
        shelf["items"][1]["thumb"],
        format!("/m/chatmedia/{UNKNOWN_MEDIA}/image")
    );

    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({
            "expires_in_s": 900,
            "items": [{"state": "ok", "id": STORED_THUMB, "url": bucket.url(STORED_THUMB)}]
        }),
    );
    let thumb_resp = rig
        .app
        .serve(
            "chatmedia",
            Request {
                path: format!("{STORED_SRC}/thumb"),
                ..Request::default()
            },
        )
        .await;
    assert_eq!(thumb_resp.status, 200);

    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({
            "expires_in_s": 900,
            "items": [{"state": "ok", "id": STORED_SRC, "url": bucket.url(STORED_SRC)}]
        }),
    );
    rig.server.json(
        "POST",
        "/chat/media/reserve",
        bucket.reserved(STORED_BACKDROP, None),
    );
    rig.server.json(
        "POST",
        &format!("/chat/media/{STORED_BACKDROP}/commit"),
        committed(STORED_BACKDROP),
    );
    let backdrop_path = format!("/chat/conversations/{conv}/backdrop");
    let applied = rig.script("PUT", &backdrop_path, Step::Json(200, view(conv, 2)));
    let upload_id = rig
        .call(
            "chat.backdrop_stored",
            json!({"conv": conv, "source": conv, "media_id": STORED_SRC}),
        )
        .await;
    assert!(!upload_id.is_null());
    rig.taken(applied).await;
    let settled: Value = rig
        .until(&key, "stored backdrop settled", |look: &Value| {
            look["preparing"] == false && look["upload"].is_null()
        })
        .await;
    assert!(settled["stored_error"].is_null());
    let sent = &rig.server.calls_to("PUT", &backdrop_path)[0].body;
    assert_eq!(sent["kind"], "image");
    assert_eq!(sent["media_id"], STORED_BACKDROP.to_string());

    let missing = rig
        .app
        .dispatch(
            "chat.backdrop_stored",
            json!({"conv": conv, "source": conv, "media_id": UNKNOWN_MEDIA}),
        )
        .await
        .unwrap_err();
    assert_eq!(missing.code, "media_missing");
    let with_err: Value = rig
        .until(&key, "stored error shown", |look: &Value| {
            look["stored_error"]["code"] == "media_missing"
        })
        .await;
    assert_eq!(with_err["preparing"], false);

    let wall = rig.root().join("stop-wall.png");
    std::fs::write(&wall, png()).unwrap();
    rig.picks.next(vec![wall]);
    rig.server.json(
        "POST",
        "/chat/media/reserve",
        bucket.reserved(STOPPED_BACKDROP, None),
    );
    bucket.hold();
    let held_id = rig.call("chat.backdrop_pick", json!({"conv": conv})).await;
    rig.until(&key, "held upload shown", |look: &Value| {
        look["upload"] == held_id
    })
    .await;
    rig.call("chat.backdrop_stop", json!({"conv": conv})).await;
    bucket.release();
    let stopped: Value = rig
        .until(&key, "backdrop stopped", |look: &Value| {
            look["upload"].is_null() && look["preparing"] == false && look["stored_error"].is_null()
        })
        .await;
    assert!(stopped["upload"].is_null());
    let uploads_dir = rig.root().join("chat").join("uploads");
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let left_files = std::fs::read_dir(&uploads_dir)
            .map(|it| it.count())
            .unwrap_or(0);
        if left_files == 0 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "uploads dir still had {left_files} files after backdrop_stop"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let report_step = rig.script(
        "POST",
        "/chat/reports",
        Step::Json(200, json!({"id": Uuid::new_v4(), "state": "open"})),
    );
    rig.call(
        "chat.backdrop_report",
        json!({"conv": conv, "media_id": STORED_BACKDROP, "reason": "spam", "comment": "  nsfw  "}),
    )
    .await;
    rig.taken(report_step).await;
    let body = &rig.server.calls_to("POST", "/chat/reports")[0].body;
    assert_eq!(
        body,
        &json!({
            "conversation_id": conv,
            "kind": "backdrop",
            "media_id": STORED_BACKDROP,
            "reason": "spam",
            "comment": "nsfw",
        })
    );

    let too_long = "x".repeat(501);
    let refused = rig
        .app
        .dispatch(
            "chat.backdrop_report",
            json!({"conv": conv, "media_id": STORED_BACKDROP, "reason": "other", "comment": too_long}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "invalid");
    assert_eq!(rig.server.calls_to("POST", "/chat/reports").len(), 1);

    rig.server.on(
        "POST",
        "/chat/reports",
        Step::Json(
            404,
            json!({"error": "chat_media_missing", "ids": [STORED_BACKDROP]}),
        ),
    );
    let gone = rig
        .app
        .dispatch(
            "chat.backdrop_report",
            json!({"conv": conv, "media_id": STORED_BACKDROP, "reason": "spam"}),
        )
        .await
        .unwrap_err();
    assert_eq!(gone.code, "media_missing");
}
