use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use sc_app::{Body, Request, Response, Scope};
use sc_chat::media::prepare_image;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::Step;
use sc_chat::{ConversationMeta, ConversationSummary};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Answer, Rig, Seed, group, id, ids, serve};

const IMAGE: Uuid = Uuid::from_u128(0x1111);
const DELETED: Uuid = Uuid::from_u128(0x2222);
const BROKEN: Uuid = Uuid::from_u128(0x3333);
const UNKNOWN: Uuid = Uuid::from_u128(0x4444);

type Objects = Arc<Mutex<HashMap<String, Vec<u8>>>>;

fn png() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([(x * 2) as u8, (y * 3) as u8, ((x + y) % 251) as u8])
    });
    let mut out = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn avatar(media_id: Uuid, objects: &Objects) -> Attachment {
    let prepared = prepare_image(&png()).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = media_id.to_string();
    attachment.thumb = None;
    objects
        .lock()
        .unwrap()
        .insert(format!("/obj/{media_id}"), prepared.image);
    attachment
}

fn with_avatar(n: u128, media_id: Uuid) -> ConversationSummary {
    ConversationSummary {
        avatar_media_id: Some(media_id),
        ..group(n, "Band")
    }
}

fn meta(attachment: Attachment) -> ConversationMeta {
    ConversationMeta {
        title: "Band".into(),
        description: String::new(),
        avatar: Some(attachment),
        backdrop: None,
    }
}

async fn get(rig: &Rig, path: &str) -> Response {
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_chatmedia_route_answers_every_case() {
    let objects: Objects = Arc::default();
    let shelf = objects.clone();
    let s3 = serve(move |hit| {
        let found = shelf.lock().unwrap().get(&hit.path).cloned();
        async move { found.map_or_else(|| Answer::status(404), Answer::bytes) }
    })
    .await;
    let rig = Rig::start().await;
    assert!(rig.app.allows(Scope::Main, "chatmedia"));
    assert!(!rig.app.allows(Scope::Shared, "chatmedia"));
    rig.phase("signed_out").await;
    let early = get(&rig, &format!("{IMAGE}/image")).await;
    assert_eq!(early.status, 503);

    rig.seed(Seed {
        convs: vec![
            with_avatar(0x1, IMAGE),
            with_avatar(0x2, DELETED),
            with_avatar(0x3, BROKEN),
        ],
        metas: vec![
            (id(0x1), meta(avatar(IMAGE, &objects))),
            (id(0x2), meta(avatar(DELETED, &objects))),
            (id(0x3), meta(avatar(BROKEN, &objects))),
        ],
        ..Seed::default()
    });
    rig.sign_in().await;
    rig.listed("the groups are listed", |list| ids(list).len() == 3)
        .await;
    assert_eq!(
        rig.conv(id(0x1)).unwrap()["avatar"],
        format!("/m/chatmedia/{IMAGE}/image")
    );
    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({"expires_in_s": 900, "items": [
            {"state": "ok", "id": IMAGE, "url": format!("{s3}/obj/{IMAGE}?X-Amz-Signature=t")}
        ]}),
    );
    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({"expires_in_s": 900, "items": [{"state": "deleted", "id": DELETED}]}),
    );
    rig.server.on(
        "POST",
        "/chat/media/urls",
        Step::Json(500, json!({"error": "chat_internal"})),
    );

    let shown = get(&rig, &format!("{IMAGE}/image")).await;
    assert_eq!(shown.status, 200);
    assert!(
        header(&shown, "content-type")
            .unwrap()
            .starts_with("image/")
    );
    assert_eq!(header(&shown, "cache-control"), Some("no-store"));
    assert_eq!(header(&shown, "access-control-allow-origin"), None);
    match &shown.body {
        Body::Bytes(bytes) => assert!(!bytes.is_empty()),
        Body::Stream(_) => panic!("the picture is one piece"),
    }
    let asked = &rig.server.calls_to("POST", "/chat/media/urls")[0].body;
    assert_eq!(asked["conversation_id"], id(0x1).to_string());

    assert_eq!(get(&rig, &format!("{DELETED}/image")).await.status, 410);
    assert_eq!(get(&rig, &format!("{BROKEN}/image")).await.status, 502);
    assert_eq!(get(&rig, &format!("{UNKNOWN}/image")).await.status, 404);
    assert_eq!(get(&rig, &format!("{IMAGE}/huge")).await.status, 400);
    assert_eq!(get(&rig, "nope").await.status, 400);
    assert_eq!(get(&rig, &format!("{IMAGE}/../x")).await.status, 400);
}
