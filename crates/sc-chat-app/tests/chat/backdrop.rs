use sc_chat::testkit::fixtures::view;
use sc_chat::testkit::{PEER, START_MS, Step};
use sc_chat::{ConversationBackdrop, ConversationSummary, RoomBackdrop};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Bucket, Rig, Seed, committed, direct, id, png, user};

const IMAGE: Uuid = Uuid::from_u128(0xbd);

pub(crate) fn seed() -> Seed {
    let peer = user(PEER, "Peer");
    let dusk = ConversationBackdrop {
        look: RoomBackdrop::Preset { id: "dusk".into() },
        by: PEER.into(),
    };
    Seed {
        convs: vec![ConversationSummary {
            backdrop: Some(dusk),
            ..direct(1, &peer)
        }],
        users: vec![peer],
        ..Seed::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_backdrop_hides_uploads_and_waits_out_the_rate_limit() {
    let bucket = Bucket::start().await;
    let rig = Rig::seeded(seed()).await;
    let conv = id(1);
    let key = format!("chat_backdrop:{conv}");
    rig.open(conv).await;
    let shown: Value = rig
        .until(&key, "the preset", |look: &Value| look["preset"] == "dusk")
        .await;
    assert_eq!(shown["hidden"], false);
    assert_eq!(shown["by"], PEER);

    rig.call("chat.backdrop_hide", json!({"conv": conv, "hidden": true}))
        .await;
    rig.until(&key, "hidden", |look: &Value| look["hidden"] == true)
        .await;
    let file = rig.root().join("chat").join("backdrop.json");
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["hidden"][format!("{conv}:preset:dusk")], START_MS);
    rig.call("chat.backdrop_hide", json!({"conv": conv, "hidden": false}))
        .await;
    rig.until(&key, "shown again", |look: &Value| look["hidden"] == false)
        .await;

    let wall = rig.root().join("wall.png");
    std::fs::write(&wall, png()).unwrap();
    rig.picks.next(vec![wall]);
    rig.server
        .json("POST", "/chat/media/reserve", bucket.reserved(IMAGE, None));
    rig.server.json(
        "POST",
        &format!("/chat/media/{IMAGE}/commit"),
        committed(IMAGE),
    );
    let path = format!("/chat/conversations/{conv}/backdrop");
    let set = rig.script("PUT", &path, Step::Json(200, view(conv, 1)));
    bucket.hold();
    let upload = rig.call("chat.backdrop_pick", json!({"conv": conv})).await;
    rig.until(&key, "the upload shows", |look: &Value| {
        look["upload"] == upload
    })
    .await;
    bucket.release();
    rig.taken(set).await;
    rig.until(&key, "the upload ends", |look: &Value| {
        look["upload"].is_null()
    })
    .await;
    let sent = &rig.server.calls_to("PUT", &path)[0].body;
    assert_eq!(sent["kind"], "image");
    assert_eq!(sent["media_id"], IMAGE.to_string());

    let until = START_MS + 60_000;
    rig.server.on(
        "PUT",
        &path,
        Step::Json(
            429,
            json!({"error": "chat_backdrop_cooldown", "until": until}),
        ),
    );
    let refused = rig
        .app
        .dispatch("chat.backdrop_set", json!({"conv": conv, "key": "dawn"}))
        .await;
    assert!(refused.is_err());
    rig.until(&key, "the limit shows", |look: &Value| {
        look["limited_until"] == until
    })
    .await;
    rig.clock.pass("the limit lapses", 60_000).await;
    rig.until(&key, "the limit is over", |look: &Value| {
        look["limited_until"].is_null()
    })
    .await;

    let asked = rig.picks.asked();
    let filter = asked[0].filter.as_ref().unwrap();
    assert_eq!(filter.extensions, vec!["png", "jpg", "jpeg", "webp"]);
}
