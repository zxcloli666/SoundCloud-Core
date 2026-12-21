use std::path::PathBuf;

use sc_chat::media::prepare_backdrop;
use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{ME, PEER, Step};
use sc_chat::{
    ConvId, ConversationBackdrop, ConversationKind, ConversationMeta, ConversationSummary,
    RoomBackdrop,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Bucket, Rig, Seed, chat, committed, direct, id, noisy, png, user};

const FIRST: Uuid = Uuid::from_u128(0xe0);
const OTHER: Uuid = Uuid::from_u128(0xe1);

fn seed() -> Seed {
    let peer = user(PEER, "Peer");
    Seed {
        convs: vec![
            direct(1, &peer),
            ConversationSummary {
                kind: ConversationKind::Saved,
                ..chat(2)
            },
        ],
        users: vec![peer],
        ..Seed::default()
    }
}

fn path(conv: ConvId) -> String {
    format!("/chat/conversations/{conv}/backdrop")
}

fn file(rig: &Rig, name: &str, bytes: &[u8]) -> PathBuf {
    let path = rig.root().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn script_upload(rig: &Rig, bucket: &Bucket, media: Uuid) {
    rig.server
        .json("POST", "/chat/media/reserve", bucket.reserved(media, None));
    rig.server.json(
        "POST",
        &format!("/chat/media/{media}/commit"),
        committed(media),
    );
}

async fn pick(rig: &Rig, conv: ConvId, wall: PathBuf) -> Value {
    rig.picks.next(vec![wall]);
    let put = rig.script("PUT", &path(conv), Step::Json(200, view(conv, 2)));
    let upload = rig.call("chat.backdrop_pick", json!({"conv": conv})).await;
    rig.taken(put).await;
    rig.until(
        &format!("chat_backdrop:{conv}"),
        "the pick settles",
        |look: &Value| look["preparing"] == false && look["upload"].is_null(),
    )
    .await;
    upload
}

fn synced_backdrop(rig: &Rig, conv: ConvId, media_id: Uuid, original: &[u8]) {
    let mut attachment = prepare_backdrop(original).unwrap().attachment;
    attachment.media_id = media_id.to_string();
    let core = rig.chat().runtime().core().unwrap();
    let mut summary = core.store.conversation(conv).unwrap().unwrap();
    summary.backdrop = Some(ConversationBackdrop {
        look: RoomBackdrop::Image { media_id },
        by: ME.into(),
    });
    core.store.put_conversations(&[summary]).unwrap();
    let meta = ConversationMeta {
        backdrop: Some(attachment),
        ..ConversationMeta::default()
    };
    core.store.put_group_meta(conv, &meta).unwrap();
}

fn sent(rig: &Rig, conv: ConvId) -> Vec<Value> {
    rig.server
        .calls_to("PUT", &path(conv))
        .into_iter()
        .map(|call| call.body["media_id"].clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_file_picked_again_in_saved_is_reused_and_another_file_is_uploaded() {
    let bucket = Bucket::start().await;
    let rig = Rig::seeded(seed()).await;
    let (dm, saved) = (id(1), id(2));
    rig.open(dm).await;
    rig.open(saved).await;
    let wall = file(&rig, "wall.png", &png());

    script_upload(&rig, &bucket, FIRST);
    assert!(!pick(&rig, dm, wall.clone()).await.is_null());
    assert_eq!(sent(&rig, dm), [json!(FIRST.to_string())]);
    synced_backdrop(&rig, dm, FIRST, &png());

    assert!(pick(&rig, saved, wall).await.is_null());
    assert_eq!(sent(&rig, saved), [json!(FIRST.to_string())]);
    assert_eq!(rig.server.calls_to("POST", "/chat/media/reserve").len(), 1);

    script_upload(&rig, &bucket, OTHER);
    let other = file(&rig, "other.png", &noisy());
    assert!(!pick(&rig, saved, other).await.is_null());
    assert_eq!(
        sent(&rig, saved),
        [json!(FIRST.to_string()), json!(OTHER.to_string())]
    );
    assert_eq!(rig.server.calls_to("POST", "/chat/media/reserve").len(), 2);
}
