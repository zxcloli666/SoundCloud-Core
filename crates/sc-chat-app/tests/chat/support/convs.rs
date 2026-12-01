use sc_chat::testkit::fixtures::{summary, view};
use sc_chat::{ConvId, ConversationKind, ConversationSummary, MemberState, UserRef};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn id(n: u128) -> ConvId {
    Uuid::from_u128(n)
}

pub fn chat(n: u128) -> ConversationSummary {
    summary(id(n), n as i64)
}

pub fn direct(n: u128, peer: &UserRef) -> ConversationSummary {
    ConversationSummary {
        peer: Some(peer.clone()),
        ..chat(n)
    }
}

pub fn group(n: u128, title: &str) -> ConversationSummary {
    ConversationSummary {
        kind: ConversationKind::Group,
        title: Some(title.to_owned()),
        ..chat(n)
    }
}

pub fn request(n: u128, peer: &UserRef) -> ConversationSummary {
    ConversationSummary {
        state: MemberState::Invited,
        accepted: false,
        ..direct(n, peer)
    }
}

pub fn user(id: &str, name: &str) -> UserRef {
    UserRef {
        id: id.to_owned(),
        name: name.to_owned(),
        avatar_url: None,
        permalink: None,
    }
}

pub fn view_of(n: u128, muted_until: Option<i64>) -> Value {
    let mut found = view(id(n), n as i64);
    found["me"]["muted_until"] = json!(muted_until);
    found
}
