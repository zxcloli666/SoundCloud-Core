use crate::support;

use sc_chat::testkit::Step;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{
    ChatError, ConversationKind, DeleteScope, EMBEDS_MAX as POST_EMBEDS_MAX, MessageBody,
    MessageRef, MessageTarget, RichText, SendInput, Span, SpanKind, TEXT_MAX,
};
use sc_chat_runtime::EMOJI_MAX_BYTES;
use support::{Kit, post};
use uuid::Uuid;

const CHAT: Uuid = Uuid::from_u128(0xc);
const ROOM: Uuid = Uuid::from_u128(0xe);

fn rich(text: &str) -> RichText {
    RichText {
        text: text.into(),
        spans: Vec::new(),
    }
}

fn input(text: RichText) -> SendInput {
    SendInput {
        conversation_id: CHAT,
        client_id: None,
        text,
        reply_to: None,
        embeds: Vec::new(),
        forward: None,
    }
}

async fn ready() -> (Kit, sc_chat_runtime::Runtime) {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    let mut room = summary(ROOM, 1);
    room.kind = ConversationKind::Room;
    store.put_conversations(&[summary(CHAT, 5), room]).unwrap();
    (kit, runtime)
}

#[tokio::test]
async fn a_post_is_queued_with_its_mentions_once_each() {
    let (_kit, runtime) = ready().await;
    let span = |user: &str| Span {
        kind: SpanKind::Mention,
        start: 0,
        len: 2,
        url: None,
        user_id: Some(user.into()),
    };
    let text = RichText {
        text: "@a @b @a".into(),
        spans: vec![span("1"), span("2"), span("1")],
    };

    let sent = runtime.send(input(text)).await.unwrap();

    assert_eq!(sent.mentions, ["1", "2"]);
    assert!(sent.mine);
    assert_eq!(sent.seq, None);
    let pending = runtime.core().unwrap().outbox.pending(CHAT).unwrap();
    assert_eq!(pending.len(), 1);
}

#[tokio::test]
async fn a_blank_or_too_long_post_is_refused() {
    let (_kit, runtime) = ready().await;

    assert_eq!(
        runtime.send(input(rich("  \n"))).await.err(),
        Some(ChatError::Invalid)
    );
    assert!(
        runtime
            .send(input(rich(&"я".repeat(TEXT_MAX))))
            .await
            .is_ok()
    );
    assert_eq!(
        runtime
            .send(input(rich(&"😀".repeat(TEXT_MAX / 2 + 1))))
            .await
            .err(),
        Some(ChatError::Invalid)
    );
}

#[tokio::test]
async fn a_post_keeps_the_embed_cap() {
    let (_kit, runtime) = ready().await;
    let embed = |n: usize| sc_chat::Embed {
        kind: sc_chat::EmbedKind::Track,
        urn: format!("soundcloud:tracks:{n}"),
        permalink: "https://soundcloud.com/a/b".into(),
        secret_token: None,
        title: "Midnight City".into(),
        artist: Some("Artist".into()),
        artwork_url: None,
        duration_ms: Some(1_000),
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    };
    let mut wide = input(rich("listen"));
    wide.embeds = (1..=POST_EMBEDS_MAX + 2).map(embed).collect();

    let sent = runtime.send(wide).await.unwrap();

    assert!(sent.embeds.len() <= POST_EMBEDS_MAX);
}

#[tokio::test]
async fn an_edit_needs_text_within_the_cap() {
    let (_kit, runtime) = ready().await;

    assert_eq!(
        runtime.edit(CHAT, 3, rich(" ")).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(
        runtime
            .edit(CHAT, 3, rich(&"x".repeat(TEXT_MAX + 1)))
            .await
            .err(),
        Some(ChatError::Invalid)
    );
    assert!(runtime.edit(CHAT, 3, rich("fixed")).await.is_ok());
}

#[tokio::test]
async fn a_reaction_emoji_is_capped_in_bytes() {
    let (_kit, runtime) = ready().await;
    let fits = "👍".repeat(EMOJI_MAX_BYTES / 4);
    let long = format!("{fits}x");

    assert_eq!(fits.len(), EMOJI_MAX_BYTES);
    assert!(runtime.react(CHAT, 3, fits, true).await.is_ok());
    assert_eq!(
        runtime.react(CHAT, 3, long, true).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(
        runtime.react(CHAT, 3, String::new(), true).await.err(),
        Some(ChatError::Invalid)
    );
}

#[tokio::test]
async fn pins_and_reactions_are_not_listed_as_pending_posts() {
    let (_kit, runtime) = ready().await;

    runtime.pin(CHAT, 2, true).await.unwrap();
    runtime.react(CHAT, 2, "🔥".into(), false).await.unwrap();

    assert!(
        runtime
            .core()
            .unwrap()
            .outbox
            .pending(CHAT)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_pending_message_is_discarded_locally() {
    let (kit, runtime) = ready().await;
    let sent = runtime.send(input(rich("never mind"))).await.unwrap();

    runtime
        .delete_message(
            CHAT,
            MessageTarget::Pending(sent.client_id),
            DeleteScope::Me,
        )
        .await
        .unwrap();

    assert!(
        runtime
            .core()
            .unwrap()
            .outbox
            .pending(CHAT)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        kit.calls("DELETE", &format!("/chat/conversations/{CHAT}/messages/3")),
        0
    );
}

#[tokio::test]
async fn deleting_for_everyone_goes_to_the_server() {
    let (kit, runtime) = ready().await;
    let path = format!("/chat/conversations/{CHAT}/messages/3");
    kit.server.on("DELETE", &path, Step::Empty(204, vec![]));

    runtime
        .delete_message(CHAT, MessageTarget::Seq(3), DeleteScope::Everyone)
        .await
        .unwrap();

    assert_eq!(kit.calls("DELETE", &path), 1);
}

#[tokio::test]
async fn deleting_for_me_hides_the_message_and_tells_the_host() {
    let (kit, runtime) = ready().await;
    let store = runtime.core().unwrap().store.clone();
    store
        .put_messages(&[post(CHAT, 1, "one"), post(CHAT, 2, "two")])
        .unwrap();

    runtime
        .delete_message(CHAT, MessageTarget::Seq(2), DeleteScope::Me)
        .await
        .unwrap();

    let page = runtime.open(CHAT).await.unwrap();
    assert_eq!(page.messages.len(), 1);
    let gone = kit.events.gone();
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0].messages[0].seq, 2);
    assert_eq!(
        kit.calls("DELETE", &format!("/chat/conversations/{CHAT}/messages/2")),
        0
    );
}

#[tokio::test]
async fn a_forward_carries_the_original_author_and_text() {
    let (_kit, runtime) = ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_messages(&[post(CHAT, 4, "pass it on")]).unwrap();
    let mut forwarded = input(rich(""));
    forwarded.conversation_id = Uuid::from_u128(0xf);
    forwarded.forward = Some(MessageRef {
        conversation_id: CHAT,
        seq: 4,
    });
    store
        .put_conversations(&[summary(forwarded.conversation_id, 1)])
        .unwrap();

    let sent = runtime.send(forwarded).await.unwrap();

    assert_eq!(sent.body, MessageBody::Text(rich("pass it on")));
    let from = sent.forwarded_from.unwrap();
    assert_eq!(from.user_id, sc_chat::testkit::PEER);
}

#[tokio::test]
async fn a_forward_from_a_room_or_of_a_missing_message_is_refused() {
    let (_kit, runtime) = ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_messages(&[post(ROOM, 2, "room talk")]).unwrap();
    let forward = |conversation_id, seq| {
        let mut sent = input(rich(""));
        sent.forward = Some(MessageRef {
            conversation_id,
            seq,
        });
        sent
    };

    assert_eq!(
        runtime.send(forward(ROOM, 2)).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(
        runtime.send(forward(CHAT, 99)).await.err(),
        Some(ChatError::NotFound)
    );
    assert_eq!(
        runtime.send(forward(Uuid::from_u128(0x404), 1)).await.err(),
        Some(ChatError::NotFound)
    );
}

#[tokio::test]
async fn an_album_cannot_be_forwarded_and_an_unknown_one_is_not_found() {
    let (_kit, runtime) = ready().await;
    let mut forwarded = input(rich(""));
    forwarded.forward = Some(MessageRef {
        conversation_id: CHAT,
        seq: 1,
    });

    assert_eq!(
        runtime.send_album(forwarded, Uuid::new_v4()).await.err(),
        Some(ChatError::Invalid)
    );
    assert_eq!(
        runtime
            .send_album(input(rich("")), Uuid::new_v4())
            .await
            .err(),
        Some(ChatError::NotFound)
    );
}

#[tokio::test]
async fn reading_up_to_a_seq_is_queued_for_the_next_sync() {
    let (_kit, runtime) = ready().await;

    runtime.mark_read(CHAT, 5).await.unwrap();
}

#[tokio::test]
async fn sending_completes_without_cancelling_an_active_long_poll() {
    use sc_chat::api::wire::b64;
    use sc_chat::sc_chat_wire::ck::seal_for_device;
    use sc_chat::testkit::START_MS;
    use serde_json::json;

    let kit = Kit::signed_in();
    kit.server.json("GET", "/chat/devices", json!([]));
    let sync_gate = kit.held.hold("POST", "/chat/sync");
    kit.server.json(
        "POST",
        "/chat/sync",
        json!({
            "pos": 1,
            "inc": Uuid::from_u128(0x1c),
            "reset": false,
            "convs": [],
            "gone": [],
            "gone_msgs": [],
            "devices": [],
            "requests_count": 0,
        }),
    );

    let runtime = kit.ready().await;
    let core = runtime.core().unwrap();
    core.store
        .set_sync_state(sc_chat::store::SyncState {
            pos: 1,
            inc: Some(Uuid::from_u128(0x1c)),
        })
        .unwrap();
    core.store.put_conversations(&[summary(CHAT, 0)]).unwrap();
    let sealed_ck = seal_for_device(
        &core.keys.box_public().unwrap(),
        CHAT.as_bytes(),
        1,
        core.device_id.as_bytes(),
        &[0x33; 32],
        [0x44; 32],
    )
    .unwrap();
    kit.server.json(
        "GET",
        &format!("/chat/conversations/{CHAT}/keys"),
        json!([{"epoch": 1, "sealed": b64::encode(&sealed_ck)}]),
    );
    let send_path = format!("/chat/conversations/{CHAT}/messages");
    let send_gate = kit.held.hold("POST", &send_path);
    kit.server.json(
        "POST",
        &send_path,
        json!({"seq": 1, "ts": START_MS + 1_000, "expires_at": null}),
    );

    sync_gate.reached().await;

    runtime
        .send(input(rich("hello during poll")))
        .await
        .unwrap();

    send_gate.reached().await;
    send_gate.open();
    send_gate.finished().await;

    assert_eq!(kit.calls("POST", "/chat/sync"), 0);
    assert_eq!(kit.calls("POST", &send_path), 1);

    sync_gate.open();
    sync_gate.finished().await;
    assert_eq!(kit.calls("POST", "/chat/sync"), 1);
}
