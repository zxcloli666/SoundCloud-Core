use sc_chat::sc_chat_wire::msg::encode_padded;
use sc_chat::sc_chat_wire::proto::{self, envelope::Body};
use sc_chat::store::{StoredContent, StoredMessage};
use sc_chat::testkit::PEER;
use sc_chat::{ConvId, MessageClass, Seq};
use uuid::Uuid;

fn envelope(body: &str) -> proto::Envelope {
    proto::Envelope {
        v: 1,
        body: Some(Body::Text(proto::Text {
            text: body.into(),
            spans: Vec::new(),
        })),
        ..Default::default()
    }
}

fn row(conversation_id: ConvId, seq: Seq, envelope: &proto::Envelope) -> StoredMessage {
    StoredMessage {
        conversation_id,
        seq,
        client_id: Uuid::new_v4(),
        sender: PEER.into(),
        sender_device: None,
        class: MessageClass::Post,
        epoch: 0,
        target_seq: None,
        ts: seq * 1_000,
        expires_at: None,
        local_only: false,
        content: StoredContent::Open(encode_padded(envelope)),
    }
}

pub fn post(conversation_id: ConvId, seq: Seq, body: &str) -> StoredMessage {
    row(conversation_id, seq, &envelope(body))
}

pub fn post_with_track(conversation_id: ConvId, seq: Seq, body: &str) -> StoredMessage {
    let mut envelope = envelope(body);
    envelope.embeds = vec![proto::Embed {
        kind: proto::EmbedKind::Track as i32,
        urn: format!("soundcloud:tracks:{seq}"),
        permalink: "https://soundcloud.com/a/b".into(),
        title: "Midnight City".into(),
        artist: "Artist".into(),
        artwork_url: "https://i1.sndcdn.com/artworks-x-t500x500.jpg".into(),
        duration_ms: 180_000,
        ..Default::default()
    }];
    row(conversation_id, seq, &envelope)
}
