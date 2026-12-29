use sc_chat::media::prepare_image;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::PEER;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Rig, entry_of, id, peer_seed, png, post_with, said};

fn picture(seq: i64) -> Uuid {
    Uuid::from_u128(0x6000 + seq as u128)
}

fn photo(seq: i64, base: &Attachment) -> Value {
    let mut attachment = base.clone();
    attachment.media_id = picture(seq).to_string();
    if let Some(thumb) = attachment.thumb.as_mut() {
        thumb.media_id = Uuid::from_u128(0x7000 + seq as u128).to_string();
    }
    let mut post = said("");
    post.attachments = vec![attachment];
    post_with(id(1), seq, PEER, post)
}

fn ids(gallery: &Value) -> Vec<Uuid> {
    serde_json::from_value(gallery["ids"].clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_gallery_pages_back_and_takes_new_photos_on_top() {
    let base = prepare_image(&png()).unwrap().attachment;
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    let key = format!("chat_gallery:{conv}");
    let photos: Vec<Value> = (2..=71).map(|seq| photo(seq, &base)).collect();
    rig.deliver(2, vec![entry_of(conv, 71, photos)]).await;

    rig.call("chat.gallery_open", json!({"conv": conv})).await;
    let first: Value = rig
        .until(&key, "the first page", |g: &Value| {
            g["loading"] == false && g["ids"].as_array().unwrap().len() == 60
        })
        .await;
    assert_eq!(first["more"], true);
    assert_eq!(ids(&first)[0], picture(71));
    assert_eq!(ids(&first)[59], picture(12));
    let shown: Value = rig.slice(&format!("chat_media:{}", picture(71))).unwrap();
    assert_eq!(shown["state"], "idle");
    assert_eq!(shown["src"], format!("/m/chatmedia/{}/image", picture(71)));

    rig.call("chat.gallery_more", json!({"conv": conv})).await;
    let all: Value = rig
        .until(&key, "the last page", |g: &Value| {
            g["more"] == false && g["loading"] == false
        })
        .await;
    let expected: Vec<Uuid> = (2..=71).rev().map(picture).collect();
    assert_eq!(ids(&all), expected);

    rig.deliver(3, vec![entry_of(conv, 72, vec![photo(72, &base)])])
        .await;
    let live: Value = rig
        .until(&key, "a new photo on top", |g: &Value| {
            g["ids"][0] == json!(picture(72))
        })
        .await;
    assert_eq!(ids(&live).len(), 71);

    rig.call("chat.gallery_close", json!({"conv": conv})).await;
    rig.absent(&key, "the gallery closes").await;
    rig.absent(&format!("chat_media:{}", picture(71)), "its pictures go")
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deletion_during_gallery_paging_is_not_resurrected() {
    let base = prepare_image(&png()).unwrap().attachment;
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    let photos = (80..=140).map(|seq| photo(seq, &base)).collect();
    rig.deliver(2, vec![entry_of(conv, 140, photos)]).await;
    rig.open(conv).await;
    rig.call("chat.load_before", json!({"conv": conv})).await;
    rig.call("chat.gallery_open", json!({"conv":conv})).await;
    let key = format!("chat_gallery:{conv}");
    let (gate, release) = crate::support::delayed(json!({"messages":[], "more":false}));
    let taken = rig.script("GET", &rig.messages(conv), gate);
    let remove = async {
        rig.taken(taken).await;
        rig.call(
            "chat.delete",
            json!({"conv":conv, "client_ids":[crate::support::client(80)],"for_all":false}),
        )
        .await;
        release.send(()).unwrap();
    };
    tokio::join!(rig.call("chat.gallery_more", json!({"conv":conv})), remove);
    let gallery: Value = rig.slice(&key).unwrap();
    assert_eq!(
        ids(&gallery),
        (81..=140).rev().map(picture).collect::<Vec<_>>()
    );
    assert_eq!(gallery["stalled"], false);
}
