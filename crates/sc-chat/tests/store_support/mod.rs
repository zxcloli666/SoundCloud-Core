#![allow(dead_code)]

mod fakes;

use sc_chat::sc_chat_wire::msg::encode_padded;
use sc_chat::sc_chat_wire::proto::{self, envelope::Body};
use sc_chat::store::{Store, StoredContent, StoredMessage};
use sc_chat::{
    ConvId, ConversationKind, ConversationSummary, MemberRole, MemberState, MessageClass,
    NotifyLevel, Seq,
};
use uuid::Uuid;

#[allow(unused_imports)]
pub use fakes::{ManualClock, MemoryKeys, Recorded, TempDir};

pub const ME: &str = "100";
pub const PEER: &str = "200";

pub fn store() -> Store {
    let store = Store::open_in_memory(&[9; 32]).unwrap();
    store.set_me(ME).unwrap();
    store
}

pub fn conv() -> ConvId {
    Uuid::new_v4()
}

pub fn envelope(body: Body) -> proto::Envelope {
    proto::Envelope {
        v: 1,
        body: Some(body),
        ..Default::default()
    }
}

pub fn text(text: &str) -> proto::Text {
    proto::Text {
        text: text.into(),
        spans: Vec::new(),
    }
}

pub fn track(title: &str) -> proto::Embed {
    proto::Embed {
        kind: proto::EmbedKind::Track as i32,
        urn: format!("soundcloud:tracks:{}", title.len()),
        permalink: "https://soundcloud.com/a/b".into(),
        title: title.into(),
        artist: "Artist".into(),
        artwork_url: "https://i1.sndcdn.com/artworks-x-t500x500.jpg".into(),
        duration_ms: 180_000,
        ..Default::default()
    }
}

pub fn image(n: u128) -> proto::Attachment {
    proto::Attachment {
        media_id: Uuid::from_u128(n).to_string(),
        kind: proto::AttachmentKind::Image as i32,
        mime: "image/webp".into(),
        size: 1_000,
        w: 640,
        h: 480,
        thumbhash: vec![1, 2, 3],
        key: vec![7; 32],
        nonce: vec![8; 24],
        sha256_plain: vec![1; 32],
        sha256_cipher: vec![2; 32],
        thumb: Some(proto::Thumb {
            media_id: Uuid::from_u128(n + 1_000).to_string(),
            key: vec![9; 32],
            nonce: vec![6; 24],
            size: 100,
            w: 320,
            h: 240,
        }),
        motion: None,
    }
}

pub fn avatar(n: u128) -> proto::Attachment {
    proto::Attachment {
        thumb: None,
        motion: None,
        ..image(n)
    }
}

pub fn album(conversation_id: ConvId, seq: Seq, body: &str, ids: &[u128]) -> StoredMessage {
    let mut envelope = envelope(Body::Text(text(body)));
    envelope.attachments = ids.iter().copied().map(image).collect();
    row(
        conversation_id,
        seq,
        PEER,
        MessageClass::Post,
        None,
        open(&envelope),
    )
}

pub fn row(
    conversation_id: ConvId,
    seq: Seq,
    sender: &str,
    class: MessageClass,
    target_seq: Option<Seq>,
    content: StoredContent,
) -> StoredMessage {
    StoredMessage {
        conversation_id,
        seq,
        client_id: Uuid::new_v4(),
        sender: sender.into(),
        sender_device: None,
        class,
        epoch: 0,
        target_seq,
        ts: seq * 1_000,
        expires_at: None,
        local_only: false,
        content,
    }
}

pub fn open(envelope: &proto::Envelope) -> StoredContent {
    StoredContent::Open(encode_padded(envelope))
}

pub fn post(conversation_id: ConvId, seq: Seq, sender: &str, body: &str) -> StoredMessage {
    row(
        conversation_id,
        seq,
        sender,
        MessageClass::Post,
        None,
        open(&envelope(Body::Text(text(body)))),
    )
}

pub fn post_with_track(
    conversation_id: ConvId,
    seq: Seq,
    body: &str,
    title: &str,
) -> StoredMessage {
    post_with_embeds(conversation_id, seq, body, vec![track(title)])
}

pub fn post_with_embeds(
    conversation_id: ConvId,
    seq: Seq,
    body: &str,
    embeds: Vec<proto::Embed>,
) -> StoredMessage {
    let mut envelope = envelope(Body::Text(text(body)));
    envelope.embeds = embeds;
    row(
        conversation_id,
        seq,
        PEER,
        MessageClass::Post,
        None,
        open(&envelope),
    )
}

pub fn edit(
    conversation_id: ConvId,
    seq: Seq,
    sender: &str,
    target: Seq,
    body: &str,
) -> StoredMessage {
    row(
        conversation_id,
        seq,
        sender,
        MessageClass::Edit,
        Some(target),
        open(&envelope(Body::Edit(proto::Edit {
            target: target as u64,
            text: Some(text(body)),
        }))),
    )
}

pub fn react(
    conversation_id: ConvId,
    seq: Seq,
    sender: &str,
    target: Seq,
    emoji: &str,
    on: bool,
) -> StoredMessage {
    row(
        conversation_id,
        seq,
        sender,
        MessageClass::React,
        Some(target),
        open(&envelope(Body::Reaction(proto::Reaction {
            target: target as u64,
            emoji: emoji.into(),
            on,
        }))),
    )
}

pub fn summary(id: ConvId, kind: ConversationKind) -> ConversationSummary {
    ConversationSummary {
        id,
        kind,
        title: Some("Group".into()),
        avatar_url: None,
        avatar_media_id: None,
        peer: None,
        role: MemberRole::Member,
        state: MemberState::Active,
        accepted: true,
        member_count: 2,
        last_seq: 0,
        last_at: 0,
        last_read_seq: 0,
        unread: 0,
        mentions: 0,
        preview: None,
        muted_until: None,
        notify: NotifyLevel::All,
        pinned_at: None,
        archived: false,
        ttl_s: None,
        room_code: None,
        history_locked: false,
        has_draft: false,
        pinged: false,
        slow_mode_s: 0,
        backdrop: None,
    }
}

pub fn count(store: &Store, sql: &str, conversation_id: ConvId) -> i64 {
    store
        .conn()
        .unwrap()
        .query_row(sql, [conversation_id.as_bytes()], |row| row.get(0))
        .unwrap()
}

pub fn committed_backdrop(store: &Store, conversation_id: ConvId, media: u128) -> Uuid {
    let upload = sc_chat::store::NewUpload {
        album: Uuid::new_v4(),
        position: 0,
        conversation_id,
        kind: sc_chat::MediaKind::Backdrop,
        image_ref: "media/backdrop.img".into(),
        thumb_ref: None,
        motion_ref: None,
        attachment: avatar(0),
    };
    let upload_id = store.enqueue_upload(&upload, 1).unwrap();
    let reserved = sc_chat::store::Reserved {
        media_id: Uuid::from_u128(media),
        thumb_media_id: None,
        motion_media_id: None,
        presign_expires_at: 100,
    };
    store.upload_reserved(upload_id, &reserved, 2).unwrap();
    store
        .upload_object_done(upload_id, sc_chat::store::UploadObject::Image, 3)
        .unwrap();
    store.upload_committed(upload_id, 4).unwrap();
    upload_id
}

pub fn backdrop(n: u128) -> proto::Attachment {
    let mut attachment = avatar(0);
    attachment.media_id = Uuid::from_u128(n).to_string();
    attachment
}
