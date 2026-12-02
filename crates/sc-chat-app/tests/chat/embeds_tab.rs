use sc_chat::envelope::{self, Content};
use sc_chat::testkit::PEER;
use sc_chat::{Embed, EmbedKind, MessageClass};
use serde_json::{Value, json};

use crate::support::{Rig, entry_of, id, peer_seed, post_with, said};

fn embed(kind: EmbedKind, tag: &str) -> Embed {
    Embed {
        kind,
        urn: format!("soundcloud:tracks:{tag}"),
        permalink: format!("https://soundcloud.com/a/{tag}"),
        secret_token: None,
        title: tag.to_owned(),
        artist: Some("Artist".into()),
        artwork_url: None,
        duration_ms: Some(120_000),
        access: None,
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    }
}

fn post_embeds(seq: i64, embeds: Vec<Embed>) -> Value {
    let mut post = said(&format!("msg {seq}"));
    post.embeds = embeds;
    post_with(id(1), seq, PEER, post)
}

fn tombstone(seq: i64, target: i64) -> Value {
    let envelope = envelope::encode(&Content::Delete { target }).unwrap();
    let at = sc_chat::crypto::MessageAt {
        conversation_id: id(1),
        epoch: 1,
        sender_device: sc_chat::testkit::PEER_DEVICE,
        client_id: crate::support::client(seq),
        class: MessageClass::Edit,
    };
    let sealed =
        sc_chat::crypto::seal_message(&sc_chat::crypto::Ck::from_bytes([7; 32]), &at, &envelope)
            .unwrap();
    json!({
        "seq": seq,
        "client_id": crate::support::client(seq),
        "sender": PEER,
        "sender_device": sc_chat::testkit::PEER_DEVICE,
        "class": MessageClass::Edit.as_str(),
        "epoch": 1,
        "target_seq": target,
        "body": sc_chat::api::wire::b64::encode(&sealed),
        "ts": sc_chat::testkit::START_MS + seq * 1000,
        "expires_at": null,
    })
}

fn titles(tab: &Value) -> Vec<String> {
    tab["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["embed"]["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn embeds_tab_pages_across_boundary_prepends_live_and_closes() {
    let rig = Rig::seeded(peer_seed()).await;
    let conv = id(1);
    let key = format!("chat_embeds:{conv}");

    let mut batch = Vec::new();
    batch.push(post_embeds(2, vec![embed(EmbedKind::Track, "old-1")]));
    batch.push(post_embeds(
        3,
        vec![
            embed(EmbedKind::Track, "boundary-0"),
            embed(EmbedKind::User, "skip-user"),
            embed(EmbedKind::Playlist, "boundary-2"),
        ],
    ));
    for seq in 4..=32 {
        let kind = if seq % 2 == 0 {
            EmbedKind::Track
        } else {
            EmbedKind::Playlist
        };
        batch.push(post_embeds(seq, vec![embed(kind, &format!("hit-{seq}"))]));
    }
    batch.push(post_embeds(
        33,
        vec![
            embed(EmbedKind::User, "user-only"),
            embed(EmbedKind::RoomInvite, "invite-only"),
        ],
    ));
    rig.deliver(2, vec![entry_of(conv, 33, batch)]).await;

    rig.call("chat.embeds_open", json!({"conv": conv})).await;
    let first: Value = rig
        .until(&key, "first embeds page", |tab: &Value| {
            tab["loading"] == false && tab["items"].as_array().unwrap().len() == 30
        })
        .await;
    assert_eq!(first["more"], true);
    assert_eq!(first["failed"], false);
    assert_eq!(first["items"][0]["embed"]["title"], "hit-32");
    assert_eq!(first["items"][29]["embed"]["title"], "boundary-0");
    assert_eq!(first["items"][29]["position"], 0);

    rig.call("chat.embeds_more", json!({"conv": conv})).await;
    let all: Value = rig
        .until(&key, "all embeds loaded", |tab: &Value| {
            tab["loading"] == false && tab["more"] == false
        })
        .await;
    let got = titles(&all);
    assert_eq!(got.len(), 32);
    assert_eq!(got[29], "boundary-0");
    assert_eq!(got[30], "boundary-2");
    assert_eq!(got[31], "old-1");
    assert!(
        !got.iter()
            .any(|t| t == "skip-user" || t == "user-only" || t == "invite-only")
    );

    rig.deliver(
        3,
        vec![entry_of(
            conv,
            34,
            vec![post_embeds(
                34,
                vec![
                    embed(EmbedKind::Track, "live-track"),
                    embed(EmbedKind::User, "live-user"),
                    embed(EmbedKind::Playlist, "live-playlist"),
                ],
            )],
        )],
    )
    .await;
    let live: Value = rig
        .until(&key, "live embeds prepended", |tab: &Value| {
            tab["items"].as_array().unwrap().len() == 34
        })
        .await;
    assert_eq!(live["items"][0]["embed"]["title"], "live-track");
    assert_eq!(live["items"][0]["position"], 0);
    assert_eq!(live["items"][1]["embed"]["title"], "live-playlist");
    assert_eq!(live["items"][1]["position"], 2);

    rig.deliver(
        4,
        vec![entry_of(
            conv,
            35,
            vec![post_embeds(
                35,
                vec![embed(EmbedKind::User, "ignored-user")],
            )],
        )],
    )
    .await;
    let still: Value = rig.slice(&key).unwrap();
    assert_eq!(still["items"].as_array().unwrap().len(), 34);

    rig.deliver(5, vec![entry_of(conv, 36, vec![tombstone(36, 34)])])
        .await;
    let pruned: Value = rig
        .until(&key, "deleted embed removed", |tab: &Value| {
            tab["items"].as_array().unwrap().len() == 32
        })
        .await;
    assert_eq!(pruned["items"][0]["embed"]["title"], "hit-32");

    rig.call("chat.embeds_close", json!({"conv": conv})).await;
    rig.absent(&key, "embeds tab closes").await;

    let missing = id(99);
    let missing_key = format!("chat_embeds:{missing}");
    rig.call("chat.embeds_open", json!({"conv": missing})).await;
    let empty: Value = rig
        .until(&missing_key, "empty embeds page", |tab: &Value| {
            tab["loading"] == false && tab["more"] == false
        })
        .await;
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["failed"], false);
}
