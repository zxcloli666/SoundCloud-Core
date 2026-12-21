use std::time::Duration;

use sc_app::Change;
use sc_chat::media::prepare_image;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::{PEER, START_MS, Step};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;

use crate::support::{
    Bucket, QUOTA, Rig, TestVault, client, config, entry_of, id, noisy, peer_seed, png, post_with,
    said,
};
use crate::uploads::{attach_bytes, expect_upload, media, upload_key, upload_until};

const IMAGE: Uuid = Uuid::from_u128(0x1a);

fn collect_media_slices(bus: &mut Receiver<Change>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && (slice.key.starts_with("chat_upload:")
                || slice.key.starts_with("chat_media:")
                || slice.key.starts_with("chat_gallery:")
                || &*slice.key == "chat.storage"
                || &*slice.key == "chat.drop")
        {
            out.push(slice.key.to_string());
        }
    }
    out
}

fn photo_msg(conv: sc_chat::ConvId, seq: i64, media_id: Uuid, base: &Attachment) -> Value {
    let mut attachment = base.clone();
    attachment.media_id = media_id.to_string();
    if let Some(thumb) = attachment.thumb.as_mut() {
        thumb.media_id = Uuid::from_u128(0x8800 + seq as u128).to_string();
    }
    let mut post = said("");
    post.attachments = vec![attachment];
    post_with(conv, seq, PEER, post)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hidden_window_finishes_upload_with_zero_ui_publishes_and_reconciles_on_show() {
    let bucket = Bucket::start().await;
    let rig = Rig::talking(3).await;
    let conv = id(1);
    rig.open(conv).await;
    expect_upload(&rig, &bucket);
    bucket.hold();

    let attached = attach_bytes(&rig, conv, "hidden.png", noisy()).await;
    let upload = attached["added"][0].clone();
    let uploading: Value = rig
        .until(&upload_key(&upload), "upload starts", |v: &Value| {
            v["state"] == "uploading" && v["staged"] == true
        })
        .await;
    assert_eq!(uploading["position"], 0);
    assert!(uploading["bytes_total"].as_u64().unwrap() > 0);

    rig.app.set_surface("main", false);
    assert!(!rig.app.drawing());
    let upload_id: Uuid = serde_json::from_value(upload.clone()).unwrap();
    let mut uploads = rig.chat().media().uploads().states().subscribe();
    let mut bus = rig.app.store().bus().subscribe();

    bucket.release();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if rig
                .chat()
                .media()
                .uploads()
                .states()
                .list()
                .into_iter()
                .any(|row| row.id == upload_id && row.state == sc_chat::UploadState::Uploaded)
            {
                break;
            }
            if let Ok(sc_chat_media::UploadChange::Set { status }) = uploads.recv().await
                && status.id == upload_id
                && status.state == sc_chat::UploadState::Uploaded
            {
                break;
            }
        }
    })
    .await
    .expect("upload finished while hidden");
    assert!(bucket.object(IMAGE).is_some());
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(collect_media_slices(&mut bus).is_empty());

    rig.app.set_surface("main", true);
    let done = upload_until(&rig, &upload, "reconciles on show", "uploaded").await;
    assert_eq!(done["percent"], 100);
    assert_eq!(done["staged"], true);
    assert_eq!(done["bytes_sent"], done["bytes_total"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn storage_delete_all_usage_and_picture_deleted_state() {
    let base = prepare_image(&png()).unwrap().attachment;
    let rig = Rig::build(TestVault::default(), false).await;
    let mut cfg = config(true);
    cfg["media"]["limits"]["restore_window_s"] = json!(20);
    rig.server.json("GET", "/chat/config", cfg);
    rig.seed(peer_seed());
    rig.go().await;

    let conv = id(1);
    let pic_id = Uuid::from_u128(0x9101);
    rig.deliver(
        2,
        vec![entry_of(conv, 2, vec![photo_msg(conv, 2, pic_id, &base)])],
    )
    .await;
    rig.open(conv).await;
    rig.until(
        &format!("chat_media:{pic_id}"),
        "picture published",
        |p: &Value| p["state"] == "idle",
    )
    .await;

    rig.server.json(
        "GET",
        "/chat/media/usage",
        json!({
            "bytes": 12_000, "reserved": 2_000, "quota": QUOTA, "files": 2,
            "conversations": [{"conversation_id": conv, "bytes": 12_000, "files": 2, "gone": false}]
        }),
    );
    rig.server.json("GET", "/chat/media/mine", json!({
        "items": [{"id": pic_id, "kind": "image", "conversation_id": conv, "thumb_id": null, "bytes": 12_000, "status": "attached", "chats": 1, "created_at": START_MS - 1_000}],
        "next_cursor": null
    }));

    rig.call("chat.storage_open", json!({})).await;
    let shelf: Value = rig
        .until("chat.storage", "loaded", |s: &Value| {
            s["usage_loaded"] == true && s["items_loaded"] == true
        })
        .await;
    assert_eq!(shelf["used"], 14_000);
    assert_eq!(shelf["reserved"], 2_000);
    assert_eq!(shelf["star"], true);
    assert_eq!(shelf["restore_window_s"], 20);
    assert!(shelf["items"][0]["placeholder"].is_string());

    rig.server.json(
        "POST",
        "/chat/media/delete",
        json!({"deleted": 2, "freed": 12_000, "used": 2_000, "quota": QUOTA}),
    );
    rig.call("chat.storage_delete_all", Value::Null).await;
    let held: Value = rig
        .until("chat.storage", "delete all undo", |s: &Value| {
            s["undo_all"] == true && s["undo_count"] == 2
        })
        .await;
    assert_eq!(held["files"], 0);
    assert!(held["items"].as_array().unwrap().is_empty());
    assert!(held["conversations"].as_array().unwrap().is_empty());
    rig.clock.napping("delete all timer", 20_000).await;
    rig.clock.pass("delete all lapses", 20_000).await;
    rig.until("chat.storage", "undo expired", |s: &Value| {
        s["undo_count"] == 0
    })
    .await;
    rig.until(&format!("chat_media:{pic_id}"), "deleted", |p: &Value| {
        p["state"] == "deleted"
    })
    .await;

    rig.server.json(
        "GET",
        "/chat/media/usage",
        json!({"bytes": 0, "reserved": 0, "quota": QUOTA, "files": 0, "conversations": []}),
    );
    rig.call("chat.storage_usage", Value::Null).await;
    let fresh: Value = rig
        .until("chat.storage", "refreshed", |s: &Value| s["used"] == 0)
        .await;
    assert_eq!(fresh["reserved"], 0);
    rig.call("chat.storage_dismiss_outcome", Value::Null).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gallery_metadata_and_gone_pruning_and_media_failed_retry() {
    let base = prepare_image(&png()).unwrap().attachment;
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    let pic1 = Uuid::from_u128(0x9201);
    let pic2 = Uuid::from_u128(0x9202);
    rig.deliver(
        2,
        vec![entry_of(
            conv,
            3,
            vec![
                photo_msg(conv, 2, pic1, &base),
                photo_msg(conv, 3, pic2, &base),
            ],
        )],
    )
    .await;

    rig.call("chat.gallery_open", json!({"conv": conv})).await;
    let key = format!("chat_gallery:{conv}");
    let gal: Value = rig
        .until(&key, "gallery items loaded", |g: &Value| {
            g["loaded"] == true && g["items"].as_array().unwrap().len() == 2
        })
        .await;
    let first = &gal["items"][0];
    assert_eq!(first["id"], pic2.to_string());
    assert_eq!(
        (first["seq"].as_i64(), first["author"].as_str()),
        (Some(3), Some(PEER))
    );
    assert_eq!(
        (first["position"].as_u64(), first["count"].as_u64()),
        (Some(0), Some(1))
    );
    assert!(first["width"].as_u64().unwrap() > 0 && first["height"].as_u64().unwrap() > 0);

    for _ in 0..3 {
        rig.server.on(
            "POST",
            "/chat/media/urls",
            Step::Json(500, json!({"error": "boom"})),
        );
    }
    assert_ne!(media(&rig, &format!("{pic2}/image")).await.status, 200);
    rig.until(&format!("chat_media:{pic2}"), "failed", |p: &Value| {
        p["state"] == "failed" && p["full_state"] == "failed"
    })
    .await;
    rig.call("chat.media_retry", json!({"id": pic2})).await;
    rig.until(&format!("chat_media:{pic2}"), "idle", |p: &Value| {
        p["state"] == "idle" && p["rev"] == 1
    })
    .await;

    rig.open(conv).await;
    let msg: Value = rig
        .until(
            &format!("chat_msg:{conv}:{}", client(3)),
            "album",
            |m: &Value| m["album"]["tiles"].as_array().is_some_and(|t| t.len() == 1),
        )
        .await;
    assert!(msg["album"]["width"].as_u64().unwrap() > 0);
    rig.call(
        "chat.delete",
        json!({"conv": conv, "client_ids": [client(3)], "for_all": false}),
    )
    .await;
    rig.until(&key, "deleted pruned", |g: &Value| {
        g["ids"] == json!([pic1]) && g["items"].as_array().unwrap().len() == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compose_attach_gate_and_upload_failure_action() {
    let rig = Rig::talking(2).await;
    let conv = id(1);
    rig.open(conv).await;
    let compose: Value = rig
        .compose_until(conv, "attach caps populated", |c| {
            c["attach_max"].as_u64().unwrap_or(0) > 0
        })
        .await;
    assert_eq!(compose["attach_gate"], "open");
    assert_eq!(compose["attach_full"], false);
    assert_eq!(compose["attach_left"], compose["attach_max"]);

    let skipped_res = attach_bytes(&rig, conv, "notes.txt", b"hello".to_vec()).await;
    assert_eq!(skipped_res["skipped"][0]["reason"], "type");
    rig.compose_until(conv, "skipped recorded", |c| {
        c["skipped"].as_array().is_some_and(|a| a.len() == 1)
    })
    .await;
    rig.call("chat.attach_skipped_clear", json!({"conv": conv}))
        .await;
    rig.compose_until(conv, "skipped cleared", |c| c["skipped"] == json!([]))
        .await;

    rig.server.on(
        "POST",
        "/chat/media/reserve",
        Step::Json(403, json!({"error": "chat_media_star_required"})),
    );
    let attached = attach_bytes(&rig, conv, "gate.png", png()).await;
    let upload = attached["added"][0].clone();
    let failed: Value = rig
        .until(&upload_key(&upload), "failure action set", |v: &Value| {
            v["state"] == "failed" && v["failure_action"] == "star"
        })
        .await;
    assert_eq!(failed["error"]["code"], "media_star_required");
    assert!(failed.get("failure_code").is_none());
    assert_eq!(failed["staged"], true);
}
