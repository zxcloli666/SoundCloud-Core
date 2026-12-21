use bytes::Bytes;
use sc_app::{Body, PickKind, Request, Response};
use sc_chat::ConvId;
use sc_chat::testkit::Step;
use sc_rpc::{Raw, RpcError};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::send::acked;
use crate::support::{
    Bucket, Rig, TestVault, committed, config, entry_of, id, noisy, peer_seed, png, posts, rows,
};

const IMAGE: Uuid = Uuid::from_u128(0x1a);
const THUMB: Uuid = Uuid::from_u128(0x1b);
const RESERVE: &str = "/chat/media/reserve";

pub async fn attach_bytes(rig: &Rig, conv: ConvId, name: &str, body: Vec<u8>) -> Value {
    attach_raw(rig, conv, name, body).await.unwrap()
}

async fn attach_raw(rig: &Rig, conv: ConvId, name: &str, body: Vec<u8>) -> Result<Value, RpcError> {
    let raw = Raw {
        body: Bytes::from(body),
        headers: vec![
            ("x-chat-conv".into(), conv.to_string()),
            ("x-chat-name".into(), name.into()),
        ],
    };
    rig.app.dispatch_bytes("chat.attach_data", raw).await
}

pub fn upload_key(upload: &Value) -> String {
    format!("chat_upload:{}", upload.as_str().unwrap())
}

pub async fn upload_until(rig: &Rig, upload: &Value, what: &str, state: &str) -> Value {
    rig.until(&upload_key(upload), what, |view: &Value| {
        view["state"] == state
    })
    .await
}

async fn refused(rig: &Rig, upload: &Value, what: &str) {
    rig.until(&upload_key(upload), what, |view: &Value| {
        view["state"] == "failed" && view["error"]["code"] == "media_star_required"
    })
    .await;
}

pub fn expect_upload(rig: &Rig, bucket: &Bucket) {
    rig.server
        .json("POST", RESERVE, bucket.reserved(IMAGE, Some(THUMB)));
    rig.server.json(
        "POST",
        &format!("/chat/media/{IMAGE}/commit"),
        committed(IMAGE),
    );
}

pub async fn media(rig: &Rig, path: &str) -> Response {
    let request = Request {
        path: path.to_owned(),
        ..Request::default()
    };
    rig.app.serve("chatmedia", request).await
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn body(response: &Response) -> Vec<u8> {
    match &response.body {
        Body::Bytes(bytes) => bytes.to_vec(),
        Body::Stream(_) => panic!("the picture is one piece"),
    }
}

async fn talking() -> Rig {
    let rig = Rig::talking(3).await;
    rig.open(id(1)).await;
    rig
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_attach_upload_with_progress_and_serve_a_local_preview() {
    let bucket = Bucket::start().await;
    let rig = talking().await;
    let conv = id(1);
    expect_upload(&rig, &bucket);
    bucket.hold();

    let attached = attach_bytes(&rig, conv, "shot.png", noisy()).await;
    assert_eq!(attached["skipped"], json!([]));
    let upload = attached["added"][0].clone();
    rig.compose_until(conv, "the composer holds it", |compose| {
        compose["attachments"] == json!([upload])
    })
    .await;
    let moving: Value = rig
        .until(
            &upload_key(&upload),
            "the put is on the wire",
            |view: &Value| view["state"] == "uploading" && view["percent"].as_u64().unwrap() > 0,
        )
        .await;
    assert_eq!(moving["conv"], conv.to_string());
    assert_eq!(moving["kind"], "image");

    let thumb = moving["thumb"].as_str().unwrap().to_owned();
    let preview = media(&rig, thumb.trim_start_matches("/m/chatmedia/")).await;
    assert_eq!(preview.status, 200);
    assert_eq!(header(&preview, "content-type"), Some("image/jpeg"));
    assert_eq!(header(&preview, "cache-control"), Some("no-store"));
    assert_eq!(header(&preview, "access-control-allow-origin"), None);
    let shown = body(&preview);
    assert_eq!(&shown[..3], &[0xff, 0xd8, 0xff]);

    bucket.release();
    let done = upload_until(&rig, &upload, "the upload waits for the send", "uploaded").await;
    assert_eq!(done["percent"], 100);
    assert_eq!(done["error"], Value::Null);
    let sealed = bucket.object(IMAGE).expect("the image went up");
    assert_ne!(&sealed[..4], b"RIFF");
    assert_ne!(&sealed[..3], &[0xff, 0xd8, 0xff]);
    assert_eq!(rig.server.calls_to("POST", RESERVE).len(), 1);

    let ack = rig.script("POST", &rig.messages(conv), acked(4));
    rig.call("chat.compose_send", json!({"conv": conv})).await;
    rig.landed(ack).await;
    rig.compose_until(conv, "the composer is empty", |compose| {
        compose["attachments"] == json!([])
    })
    .await;
    let thread = rig
        .thread_until(conv, "the photo row", |thread| rows(thread).len() == 3)
        .await;
    let mine = *rows(&thread).last().unwrap();
    let sent = rig
        .msg_until(conv, mine, "the photo is acked", |msg| {
            msg["tick"] == "sent"
        })
        .await;
    assert_eq!(sent["media"], json!([IMAGE]));
    assert_eq!(
        rig.server
            .calls_to("POST", &format!("/chat/media/{IMAGE}/commit"))
            .len(),
        1
    );
    rig.absent(&upload_key(&upload), "the sent upload").await;

    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({"expires_in_s": 900, "items": [{"state": "ok", "id": IMAGE, "url": bucket.url(IMAGE)}]}),
    );
    let fetched = media(&rig, &format!("{IMAGE}/image")).await;
    assert_eq!(fetched.status, 200);
    assert_eq!(header(&fetched, "access-control-allow-origin"), None);
    assert_eq!(header(&fetched, "cache-control"), Some("no-store"));
    let opened = body(&fetched);
    assert_ne!(opened, sealed);
    assert!(
        header(&fetched, "content-type")
            .unwrap()
            .starts_with("image/")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn picker_and_bytes_keep_kinds_and_caps_and_cancel() {
    let rig = Rig::build(TestVault::default(), false).await;
    let mut tight = config(true);
    tight["media"]["limits"]["album_max"] = json!(2);
    rig.server.json("GET", "/chat/config", tight);
    rig.seed(peer_seed());
    rig.go().await;
    let caps: Value = rig.slice("chat.config").unwrap();
    assert_eq!(caps["media"]["album_max"], 2);
    assert_eq!(caps["media"]["room_album_max"], 4);
    assert_eq!(caps["media"]["restore_window_s"], 15);
    let conv = id(1);
    rig.deliver(2, vec![entry_of(conv, 3, posts(conv, 2..=3))])
        .await;
    rig.open(conv).await;

    let dir = rig.root().join("picked");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("one.png"), png()).unwrap();
    std::fs::write(dir.join("notes.txt"), b"plain").unwrap();
    rig.picks
        .next(vec![dir.join("one.png"), dir.join("notes.txt")]);
    let picked = rig.call("chat.attach_pick", json!({"conv": conv})).await;
    assert_eq!(picked["added"].as_array().unwrap().len(), 1);
    assert_eq!(
        picked["skipped"],
        json!([{"name": "notes.txt", "reason": "type"}])
    );
    let asked = rig.picks.asked();
    assert_eq!(asked[0].kind, PickKind::Files);

    let broken = attach_bytes(&rig, conv, "", b"not a picture".to_vec()).await;
    assert_eq!(
        broken["skipped"],
        json!([{"name": "", "reason": "invalid"}])
    );
    let second = attach_bytes(&rig, conv, "two.png", png()).await;
    let third = attach_bytes(&rig, conv, "three.png", png()).await;
    assert_eq!(third["added"], json!([]));
    assert_eq!(
        third["skipped"],
        json!([{"name": "three.png", "reason": "full"}])
    );
    let first = picked["added"][0].clone();
    let second = second["added"][0].clone();
    rig.compose_until(conv, "two in the album", |compose| {
        compose["attachments"] == json!([first, second])
    })
    .await;

    rig.call("chat.upload_cancel", json!({"id": first})).await;
    rig.absent(&upload_key(&first), "the canceled upload").await;
    rig.compose_until(conv, "one left", |compose| {
        compose["attachments"] == json!([second])
    })
    .await;
    rig.call("chat.attach_remove", json!({"conv": conv, "id": second}))
        .await;
    rig.compose_until(conv, "the album is gone", |compose| {
        compose["attachments"] == json!([])
    })
    .await;
    let stranger = rig
        .app
        .dispatch("chat.attach_remove", json!({"conv": conv, "id": IMAGE}))
        .await;
    assert!(stranger.is_err());
    let elsewhere = attach_raw(&rig, id(9), "x.png", png()).await;
    assert!(elsewhere.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_upload_keeps_its_error_across_a_restart_and_retries() {
    let bucket = Bucket::start().await;
    let rig = talking().await;
    let conv = id(1);
    rig.server.on(
        "POST",
        RESERVE,
        Step::Json(403, json!({"error": "chat_media_star_required"})),
    );
    let attached = attach_bytes(&rig, conv, "shot.png", png()).await;
    let upload = attached["added"][0].clone();
    refused(&rig, &upload, "the upload is refused").await;

    let rig = rig.reopened().await;
    rig.open(conv).await;
    refused(&rig, &upload, "the error survives").await;
    rig.compose_until(conv, "the album comes back", |compose| {
        compose["attachments"] == json!([upload])
    })
    .await;

    expect_upload(&rig, &bucket);
    rig.call("chat.upload_retry", json!({"id": upload})).await;
    let done = upload_until(&rig, &upload, "the retry goes up", "uploaded").await;
    assert_eq!(done["error"], Value::Null);
    let rig = rig.reopened().await;
    rig.open(conv).await;
    let kept = upload_until(&rig, &upload, "the cleared error stays cleared", "uploaded").await;
    assert_eq!(kept["error"], Value::Null);
}
