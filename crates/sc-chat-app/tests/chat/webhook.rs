use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use sc_app::{Body, Request, Response};
use sc_chat::envelope::PostWebhook;
use sc_chat::media::prepare_avatar;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::PEER;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Answer, Rig, Seed, client, entry_of, group, id, post_with, said, seqs, serve,
};

const WEBHOOK_SENDER: &str = "webhook:discord";
const AVATAR_A: Uuid = Uuid::from_u128(0xa001);
const AVATAR_B: Uuid = Uuid::from_u128(0xa002);

type Objects = Arc<Mutex<HashMap<String, Vec<u8>>>>;

fn png_bytes() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(64, 64, |x, y| {
        image::Rgb([(x * 3) as u8, (y * 2) as u8, ((x + y) % 251) as u8])
    });
    let mut out = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn webhook_avatar(media_id: Uuid, objects: &Objects) -> Attachment {
    let prepared = prepare_avatar(&png_bytes()).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = media_id.to_string();
    objects
        .lock()
        .unwrap()
        .insert(format!("/obj/{media_id}"), prepared.image);
    attachment
}

fn webhook_post(
    conv: Uuid,
    seq: i64,
    body: &str,
    name: &str,
    source: &str,
    avatar: Option<Attachment>,
) -> Value {
    let mut post = said(body);
    post.webhook = Some(Box::new(PostWebhook {
        name: name.into(),
        source: source.into(),
        avatar,
    }));
    post_with(conv, seq, WEBHOOK_SENDER, post)
}

async fn get_media(rig: &Rig, path: &str) -> Response {
    let request = Request {
        path: path.to_owned(),
        ..Request::default()
    };
    rig.app.serve("chatmedia", request).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webhook_messages_map_group_reply_serve_avatars_and_skip_user_cards() {
    let objects: Objects = Arc::default();
    let shelf = objects.clone();
    let s3 = serve(move |hit| {
        let found = shelf.lock().unwrap().get(&hit.path).cloned();
        async move { found.map_or_else(|| Answer::status(404), Answer::bytes) }
    })
    .await;

    let conv = id(0x55);
    let rig = Rig::seeded(Seed {
        convs: vec![group(0x55, "News")],
        ..Seed::default()
    })
    .await;

    let avatar_a = webhook_avatar(AVATAR_A, &objects);
    let avatar_b = webhook_avatar(AVATAR_B, &objects);

    let mut reply_post = said("thanks for the update");
    reply_post.reply_to = Some(1);

    rig.deliver(
        2,
        vec![entry_of(
            conv,
            5,
            vec![
                webhook_post(conv, 1, "first", "Alice", "discord", Some(avatar_a.clone())),
                webhook_post(conv, 2, "second", "Alice", "discord", Some(avatar_a)),
                webhook_post(conv, 3, "third", "Bob", "discord", Some(avatar_b)),
                webhook_post(conv, 4, "fourth", "Bob", "discord", None),
                post_with(conv, 5, PEER, reply_post),
            ],
        )],
    )
    .await;

    let thread = rig.open(conv).await;
    assert_eq!(seqs(&thread), vec![1, 2, 3, 4, 5]);

    let m1 = rig.msg(conv, client(1)).unwrap();
    let m2 = rig.msg(conv, client(2)).unwrap();
    let m3 = rig.msg(conv, client(3)).unwrap();
    let m4 = rig.msg(conv, client(4)).unwrap();
    let m5 = rig.msg(conv, client(5)).unwrap();

    assert_eq!(
        m1["webhook"],
        json!({
            "name": "Alice",
            "source": "discord",
            "avatar": format!("/m/chatmedia/{AVATAR_A}/image"),
        })
    );
    assert_eq!(m1["media"], json!([]));
    assert_eq!((&m1["first"], &m1["last"]), (&json!(true), &json!(false)));
    assert_eq!((&m2["first"], &m2["last"]), (&json!(false), &json!(true)));
    assert_eq!((&m3["first"], &m3["last"]), (&json!(true), &json!(true)));
    assert_eq!((&m4["first"], &m4["last"]), (&json!(true), &json!(true)));
    assert_eq!(
        m4["webhook"],
        json!({
            "name": "Bob",
            "source": "discord",
            "avatar": null,
        })
    );

    assert_eq!(m5["reply"]["seq"], json!(1));
    assert_eq!(m5["reply"]["author"], json!(WEBHOOK_SENDER));
    assert_eq!(m5["reply"]["webhook_name"], json!("Alice"));

    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({
            "expires_in_s": 900,
            "items": [
                {"state": "ok", "id": AVATAR_A, "url": format!("{s3}/obj/{AVATAR_A}?X-Amz-Signature=t")}
            ]
        }),
    );

    let shown = get_media(&rig, &format!("{AVATAR_A}/image")).await;
    assert_eq!(shown.status, 200);
    match &shown.body {
        Body::Bytes(bytes) => assert!(!bytes.is_empty()),
        Body::Stream(_) => panic!("expected bytes"),
    }
    let asked = &rig.server.calls_to("POST", "/chat/media/urls")[0].body;
    assert_eq!(asked["conversation_id"], conv.to_string());

    let actions = rig
        .call(
            "chat.actions",
            json!({"conv": conv.to_string(), "client_id": client(1).to_string()}),
        )
        .await;
    assert_eq!(actions["report"], json!(false));
    assert_eq!(actions["can_sanction"], json!(false));
    assert_eq!(actions["reply"], json!(true));
    assert_eq!(actions["react"], json!(true));

    assert!(
        rig.server
            .calls_to("GET", "/chat/users/webhook%3Adiscord/card")
            .is_empty()
    );
    assert!(
        rig.server
            .calls_to("GET", "/chat/users/webhook:discord/card")
            .is_empty()
    );
}
