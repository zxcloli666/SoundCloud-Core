use sc_chat_wire::msg::{
    Class, ENVELOPE_VERSION, MessageAad, WEBHOOK_DEVICE_ID, WEBHOOK_NAME_MAX, WEBHOOK_SOURCE_MAX,
    WEBHOOK_USER_PREFIX, is_webhook_user, open, seal,
};
use sc_chat_wire::prost::Message;
use sc_chat_wire::proto::{
    Attachment, AttachmentKind, Envelope, Text, WebhookAuthor, envelope::Body,
};

fn avatar() -> Attachment {
    Attachment {
        media_id: "00000000-0000-0000-0000-000000000042".into(),
        kind: AttachmentKind::Image as i32,
        mime: "image/webp".into(),
        size: 1024,
        w: 256,
        h: 256,
        thumbhash: vec![1, 2, 3],
        key: vec![0xaa; 32],
        nonce: vec![0xbb; 24],
        sha256_plain: vec![0xcc; 32],
        sha256_cipher: vec![0xdd; 32],
        thumb: None,
        motion: None,
    }
}

#[test]
fn webhook_constants_and_helper_match_contract() {
    assert_eq!(WEBHOOK_USER_PREFIX, "webhook:");
    assert_eq!(WEBHOOK_NAME_MAX, 64);
    assert_eq!(WEBHOOK_SOURCE_MAX, 24);
    assert_eq!(
        WEBHOOK_DEVICE_ID,
        [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x70, 0x00, 0x80, 0x00, 0x77, 0x65, 0x62, 0x68,
            0x6f, 0x6f
        ]
    );
    assert!(is_webhook_user("webhook:discord"));
    assert!(is_webhook_user("webhook:"));
    assert!(!is_webhook_user("12345"));
    assert!(!is_webhook_user(""));
}

#[test]
fn webhook_author_round_trips_and_stays_out_of_attachments() {
    let envelope = Envelope {
        v: ENVELOPE_VERSION,
        body: Some(Body::Text(Text {
            text: "breaking news".into(),
            spans: Vec::new(),
        })),
        webhook: Some(WebhookAuthor {
            name: "News Bot".into(),
            source: "discord".into(),
            avatar: Some(avatar()),
        }),
        ..Envelope::default()
    };

    let bytes = envelope.encode_to_vec();
    let decoded = Envelope::decode(bytes.as_slice()).unwrap();
    assert_eq!(decoded, envelope);
    assert!(decoded.attachments.is_empty());

    let ck = [7u8; 32];
    let aad = MessageAad {
        conv: [1u8; 16],
        epoch: 1,
        sender_device: WEBHOOK_DEVICE_ID,
        client_id: [2u8; 16],
        class: Class::Post,
    };
    let sealed = seal(&ck, &aad, [3u8; 24], &envelope).unwrap();
    let mut opened = open(&ck, &aad, &sealed).unwrap();
    opened.padding.clear();
    assert_eq!(opened, envelope);
}

#[test]
fn webhook_avatar_keys_never_reach_debug_output() {
    let envelope = Envelope {
        webhook: Some(WebhookAuthor {
            name: "Alice".into(),
            source: "discord".into(),
            avatar: Some(avatar()),
        }),
        ..Envelope::default()
    };
    let printed = format!("{envelope:?}");
    assert!(!printed.contains("170, 170"), "{printed}");
    assert!(!printed.contains("187, 187"), "{printed}");
    assert!(printed.contains("key: <32 bytes>"), "{printed}");
}

#[test]
fn old_client_ignoring_field_21_sees_plain_text_without_attachments() {
    #[derive(Clone, PartialEq, Message)]
    struct LegacyEnvelope {
        #[prost(uint32, tag = "1")]
        v: u32,
        #[prost(message, optional, tag = "2")]
        text: Option<Text>,
        #[prost(message, repeated, tag = "18")]
        attachments: Vec<Attachment>,
    }

    let envelope = Envelope {
        v: ENVELOPE_VERSION,
        body: Some(Body::Text(Text {
            text: "news post".into(),
            spans: Vec::new(),
        })),
        webhook: Some(WebhookAuthor {
            name: "Reporter".into(),
            source: "discord".into(),
            avatar: Some(avatar()),
        }),
        ..Envelope::default()
    };

    let legacy = LegacyEnvelope::decode(envelope.encode_to_vec().as_slice()).unwrap();
    assert_eq!(legacy.v, ENVELOPE_VERSION);
    assert_eq!(legacy.text.unwrap().text, "news post");
    assert!(legacy.attachments.is_empty());
}
