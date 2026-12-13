use crate::store_support;

use sc_chat::api::wire::ConversationView;
use sc_chat::envelope::{self, Content, Post, PostWebhook};
use sc_chat::media::AVATAR_SERVER_CAP;
use sc_chat::sc_chat_wire::msg::{WEBHOOK_NAME_MAX, WEBHOOK_SOURCE_MAX};
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::sc_chat_wire::proto::{self, Envelope, envelope::Body};
use sc_chat::testkit::fixtures::{summary as fixture_summary, view};
use sc_chat::testkit::real::real;
use sc_chat::{
    AttachmentKind, ChatError, ConversationKind, HistoryQuery, MessageAttachment, MessageBody,
    MessageClass, RichText, WebhookAuthor,
};
use serde_json::json;
use store_support::{avatar, conv, edit, envelope, image, open, row, store, summary, text};
use uuid::Uuid;

const WEBHOOK_SENDER: &str = "webhook:discord";

fn post(text: &str, webhook: Option<PostWebhook>) -> Post {
    Post {
        text: RichText {
            text: text.into(),
            spans: Vec::new(),
        },
        reply_to: None,
        mentions: Vec::new(),
        embeds: Vec::new(),
        attachments: Vec::new(),
        forwarded_from: None,
        webhook: webhook.map(Box::new),
    }
}

fn round_trip(content: &Content) -> Content {
    let bytes = envelope::encode(content).unwrap().encode_to_vec();
    envelope::decode(&Envelope::decode(bytes.as_slice()).unwrap()).unwrap()
}

fn webhook_row(
    conv_id: Uuid,
    seq: i64,
    body: &str,
    name: &str,
    source: &str,
    avatar_id: Option<u128>,
    album_ids: &[u128],
) -> sc_chat::store::StoredMessage {
    let mut env = envelope(Body::Text(text(body)));
    env.attachments = album_ids.iter().copied().map(image).collect();
    env.webhook = Some(proto::WebhookAuthor {
        name: name.into(),
        source: source.into(),
        avatar: avatar_id.map(avatar),
    });
    row(
        conv_id,
        seq,
        WEBHOOK_SENDER,
        MessageClass::Post,
        None,
        open(&env),
    )
}

#[test]
fn webhook_author_encodes_and_decodes_with_and_without_avatar() {
    let without_avatar = Content::Post(post(
        "news item",
        Some(PostWebhook {
            name: "  News Bot  ".into(),
            source: "  Discord ".into(),
            avatar: None,
        }),
    ));
    let Content::Post(decoded) = round_trip(&without_avatar) else {
        panic!("expected post");
    };
    assert_eq!(
        decoded.webhook.as_deref(),
        Some(&PostWebhook {
            name: "News Bot".into(),
            source: "discord".into(),
            avatar: None,
        })
    );

    let with_avatar = Content::Post(post(
        "with icon",
        Some(PostWebhook {
            name: "Alice".into(),
            source: String::new(),
            avatar: Some(avatar(42)),
        }),
    ));
    let Content::Post(decoded) = round_trip(&with_avatar) else {
        panic!("expected post");
    };
    assert_eq!(
        decoded.webhook.as_deref(),
        Some(&PostWebhook {
            name: "Alice".into(),
            source: "webhook".into(),
            avatar: Some(avatar(42)),
        })
    );
}

#[test]
fn invalid_webhook_fields_reject_on_encode_and_degrade_on_decode() {
    let too_long_name = "a".repeat(WEBHOOK_NAME_MAX + 1);
    let too_long_source = "x".repeat(WEBHOOK_SOURCE_MAX + 1);

    for bad in [
        PostWebhook {
            name: "   ".into(),
            source: "discord".into(),
            avatar: None,
        },
        PostWebhook {
            name: too_long_name.clone(),
            source: "discord".into(),
            avatar: None,
        },
        PostWebhook {
            name: "Alice".into(),
            source: "bad source!".into(),
            avatar: None,
        },
        PostWebhook {
            name: "Alice".into(),
            source: too_long_source.clone(),
            avatar: None,
        },
        PostWebhook {
            name: "Alice".into(),
            source: "discord".into(),
            avatar: Some(image(1)),
        },
    ] {
        assert_eq!(
            envelope::encode(&Content::Post(post("hi", Some(bad)))).err(),
            Some(ChatError::Invalid)
        );
    }

    for bad_name in ["", "   ", &too_long_name] {
        let mut env = envelope(Body::Text(text("hi")));
        env.webhook = Some(proto::WebhookAuthor {
            name: bad_name.into(),
            source: "discord".into(),
            avatar: Some(avatar(1)),
        });
        let Content::Post(decoded) = envelope::decode(&env).unwrap() else {
            panic!("expected post");
        };
        assert_eq!(decoded.webhook, None);
    }

    for bad_source in ["", "   ", "bad source!", &too_long_source] {
        let mut env = envelope(Body::Text(text("hi")));
        env.webhook = Some(proto::WebhookAuthor {
            name: "Alice".into(),
            source: bad_source.into(),
            avatar: None,
        });
        let Content::Post(decoded) = envelope::decode(&env).unwrap() else {
            panic!("expected post");
        };
        assert_eq!(
            decoded.webhook.as_deref(),
            Some(&PostWebhook {
                name: "Alice".into(),
                source: "webhook".into(),
                avatar: None,
            })
        );
    }
}

#[test]
fn invalid_webhook_avatar_degrades_to_none_while_keeping_author() {
    let mut oversized = avatar(1);
    oversized.size = AVATAR_SERVER_CAP as u64 + 1;

    let mut bad_mime = avatar(2);
    bad_mime.mime = "application/octet-stream".into();

    let mut short_key = avatar(3);
    short_key.key.truncate(16);

    let mut short_nonce = avatar(4);
    short_nonce.nonce.truncate(12);

    let mut bad_id = avatar(5);
    bad_id.media_id = "not-a-uuid".into();

    let mut zero_dim = avatar(6);
    zero_dim.w = 0;

    let with_thumb = image(7);

    for bad_avatar in [
        oversized,
        bad_mime,
        short_key,
        short_nonce,
        bad_id,
        zero_dim,
        with_thumb,
    ] {
        let mut env = envelope(Body::Text(text("news")));
        env.webhook = Some(proto::WebhookAuthor {
            name: "Reporter".into(),
            source: "discord".into(),
            avatar: Some(bad_avatar),
        });
        let Content::Post(decoded) = envelope::decode(&env).unwrap() else {
            panic!("expected post");
        };
        assert_eq!(
            decoded.webhook.as_deref(),
            Some(&PostWebhook {
                name: "Reporter".into(),
                source: "discord".into(),
                avatar: None,
            })
        );
    }
}

#[test]
fn webhook_avatar_resolves_in_store_stays_out_of_gallery_and_survives_edits() {
    let store = store();
    let id = conv();
    store
        .put_conversations(&[summary(id, ConversationKind::Public)])
        .unwrap();

    store
        .put_messages(&[
            webhook_row(id, 1, "original", "Alice", "discord", Some(101), &[]),
            webhook_row(id, 2, "with photo", "Bob", "discord", Some(102), &[201]),
        ])
        .unwrap();

    let page = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 10,
            },
        )
        .unwrap();
    assert_eq!(page.messages.len(), 2);

    let first = &page.messages[0];
    assert!(first.attachments.is_empty());
    assert_eq!(
        first.webhook,
        Some(WebhookAuthor {
            name: "Alice".into(),
            source: "discord".into(),
            avatar: Some(MessageAttachment {
                media_id: Uuid::from_u128(101),
                kind: AttachmentKind::Image,
                size: 1_000,
                w: 640,
                h: 480,
                thumbhash: vec![1, 2, 3],
                motion: false,
            }),
        })
    );
    assert_eq!(
        store.attachment(id, Uuid::from_u128(101)).unwrap(),
        Some(avatar(101))
    );

    let second = &page.messages[1];
    assert_eq!(second.attachments.len(), 1);
    assert_eq!(second.attachments[0].media_id, Uuid::from_u128(201));
    assert_eq!(
        store.attachment(id, Uuid::from_u128(102)).unwrap(),
        Some(avatar(102))
    );
    assert_eq!(
        store.attachment(id, Uuid::from_u128(201)).unwrap(),
        Some(image(201))
    );

    let gallery = store.images_before(id, None, 10).unwrap();
    let gallery_seqs: Vec<i64> = gallery.messages.iter().filter_map(|m| m.seq).collect();
    assert_eq!(gallery_seqs, vec![2]);
    assert_eq!(gallery.messages[0].attachments.len(), 1);
    assert_eq!(
        gallery.messages[0].attachments[0].media_id,
        Uuid::from_u128(201)
    );

    store
        .put_messages(&[edit(id, 3, WEBHOOK_SENDER, 1, "edited text")])
        .unwrap();
    let after_edit = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 10,
            },
        )
        .unwrap();
    let edited = &after_edit.messages[0];
    assert_eq!(
        edited.body,
        MessageBody::Text(RichText {
            text: "edited text".into(),
            spans: Vec::new(),
        })
    );
    assert_eq!(edited.webhook, first.webhook);
    assert_eq!(
        store.attachment(id, Uuid::from_u128(101)).unwrap(),
        Some(avatar(101))
    );

    let delete = row(
        id,
        4,
        WEBHOOK_SENDER,
        MessageClass::Edit,
        Some(1),
        open(&envelope(Body::Delete(proto::Delete { target: 1 }))),
    );
    store.put_messages(&[delete]).unwrap();
    let after_delete = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 10,
            },
        )
        .unwrap();
    assert_eq!(after_delete.messages[0].body, MessageBody::Deleted);
    assert_eq!(after_delete.messages[0].webhook, None);
    assert_eq!(store.attachment(id, Uuid::from_u128(101)).unwrap(), None);
}

#[tokio::test]
async fn sync_skips_remote_user_card_lookup_for_webhook_users() {
    let conv_id = Uuid::from_u128(0xabc);
    let rig = real(&[fixture_summary(conv_id, 0)]);
    let mut raw = view(conv_id, 0);
    raw["peer"] = json!(WEBHOOK_SENDER);
    let view: ConversationView = serde_json::from_value(raw).unwrap();

    let adopted = rig.engine.adopt(&view).await.unwrap();
    assert_eq!(
        adopted.peer.as_ref().map(|peer| peer.id.as_str()),
        Some(WEBHOOK_SENDER)
    );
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

#[test]
fn regular_sender_cannot_spoof_webhook_metadata_or_avatar() {
    let store = store();
    let id = conv();
    store
        .put_conversations(&[summary(id, ConversationKind::Public)])
        .unwrap();

    let mut env = envelope(Body::Text(text("spoofed")));
    env.webhook = Some(proto::WebhookAuthor {
        name: "Admin".into(),
        source: "discord".into(),
        avatar: Some(avatar(202)),
    });
    let spoofed = row(id, 1, "u:attacker", MessageClass::Post, None, open(&env));
    store.put_messages(&[spoofed]).unwrap();

    let page = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 10,
            },
        )
        .unwrap();
    assert_eq!(page.messages.len(), 1);
    assert_eq!(page.messages[0].webhook, None);
    assert_eq!(store.attachment(id, Uuid::from_u128(202)).unwrap(), None);
}
