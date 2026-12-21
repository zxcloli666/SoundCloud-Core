use sc_chat::media::prepare_image;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{ME, PEER, Step};
use sc_chat::{
    ConvId, ConversationBackdrop, ConversationKind, ConversationMeta, ConversationSummary,
    RoomBackdrop,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Bucket, Rig, Seed, chat, committed, direct, group, id, png, user};

const OWN: Uuid = Uuid::from_u128(0xd0);
const THEIRS: Uuid = Uuid::from_u128(0xd1);
const FRESH: Uuid = Uuid::from_u128(0xd2);

fn picture(media_id: Uuid, bucket: &Bucket) -> Attachment {
    let prepared = prepare_image(&png()).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = media_id.to_string();
    attachment.thumb = None;
    bucket.put(media_id, prepared.image);
    attachment
}

fn shown(media_id: Uuid, by: &str) -> Option<ConversationBackdrop> {
    Some(ConversationBackdrop {
        look: RoomBackdrop::Image { media_id },
        by: by.into(),
    })
}

fn backdrop_meta(attachment: Attachment) -> ConversationMeta {
    ConversationMeta {
        backdrop: Some(attachment),
        ..ConversationMeta::default()
    }
}

fn seed(bucket: &Bucket) -> Seed {
    let peer = user(PEER, "Peer");
    Seed {
        convs: vec![
            ConversationSummary {
                backdrop: shown(OWN, ME),
                ..direct(1, &peer)
            },
            ConversationSummary {
                kind: ConversationKind::Saved,
                ..chat(2)
            },
            ConversationSummary {
                backdrop: shown(THEIRS, PEER),
                ..group(3, "Band")
            },
        ],
        users: vec![peer],
        metas: vec![
            (id(1), backdrop_meta(picture(OWN, bucket))),
            (id(3), backdrop_meta(picture(THEIRS, bucket))),
        ],
        ..Seed::default()
    }
}

fn path(conv: ConvId) -> String {
    format!("/chat/conversations/{conv}/backdrop")
}

fn script_upload(rig: &Rig, bucket: &Bucket, source: Uuid) {
    rig.server.json(
        "POST",
        "/chat/media/urls",
        json!({"expires_in_s": 900, "items": [{"state": "ok", "id": source, "url": bucket.url(source)}]}),
    );
    rig.server
        .json("POST", "/chat/media/reserve", bucket.reserved(FRESH, None));
    rig.server.json(
        "POST",
        &format!("/chat/media/{FRESH}/commit"),
        committed(FRESH),
    );
}

async fn stored(rig: &Rig, conv: ConvId, source: ConvId, media_id: Uuid) -> Value {
    rig.call(
        "chat.backdrop_stored",
        json!({"conv": conv, "source": source, "media_id": media_id}),
    )
    .await
}

async fn settled(rig: &Rig, conv: ConvId) -> Value {
    rig.until(
        &format!("chat_backdrop:{conv}"),
        "the backdrop settles",
        |look: &Value| look["preparing"] == false && look["upload"].is_null(),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_own_backdrop_goes_to_saved_as_is_and_a_foreign_one_is_uploaded() {
    let bucket = Bucket::start().await;
    let rig = Rig::seeded(seed(&bucket)).await;
    let saved = id(2);
    rig.open(saved).await;

    let reused = rig.script("PUT", &path(saved), Step::Json(200, view(saved, 2)));
    assert!(stored(&rig, saved, id(1), OWN).await.is_null());
    rig.taken(reused).await;
    assert!(settled(&rig, saved).await["stored_error"].is_null());
    let sent = &rig.server.calls_to("PUT", &path(saved))[0].body;
    assert_eq!(sent["kind"], "image");
    assert_eq!(sent["media_id"], OWN.to_string());
    assert!(rig.server.calls_to("POST", "/chat/media/urls").is_empty());
    assert!(
        rig.server
            .calls_to("POST", "/chat/media/reserve")
            .is_empty()
    );

    script_upload(&rig, &bucket, THEIRS);
    let uploaded = rig.script("PUT", &path(saved), Step::Json(200, view(saved, 2)));
    assert!(!stored(&rig, saved, id(3), THEIRS).await.is_null());
    rig.taken(uploaded).await;
    settled(&rig, saved).await;
    let puts = rig.server.calls_to("PUT", &path(saved));
    assert_eq!(puts.len(), 2, "no reuse try for a foreign picture");
    assert_eq!(puts[1].body["media_id"], FRESH.to_string());
    assert_eq!(rig.server.calls_to("POST", "/chat/media/reserve").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_reuse_falls_back_to_an_upload() {
    let bucket = Bucket::start().await;
    let rig = Rig::seeded(seed(&bucket)).await;
    let saved = id(2);
    rig.open(saved).await;

    let refused = rig.script(
        "PUT",
        &path(saved),
        Step::Json(409, json!({"error": "chat_media_missing", "ids": [OWN]})),
    );
    script_upload(&rig, &bucket, OWN);
    let uploaded = rig.script("PUT", &path(saved), Step::Json(200, view(saved, 2)));
    assert!(!stored(&rig, saved, id(1), OWN).await.is_null());
    rig.taken(refused).await;
    rig.taken(uploaded).await;
    assert!(settled(&rig, saved).await["stored_error"].is_null());
    let puts = rig.server.calls_to("PUT", &path(saved));
    assert_eq!(puts[0].body["media_id"], OWN.to_string());
    assert_eq!(puts[1].body["media_id"], FRESH.to_string());
    assert_eq!(rig.server.calls_to("POST", "/chat/media/reserve").len(), 1);
}
