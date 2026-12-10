use crate::store_support;

use sc_chat::sc_chat_wire::proto;
use sc_chat::store::{StoredContent, SyncState};
use sc_chat::{HistoryQuery, Message, MessageBody, MessageClass, SystemEvent, SystemKind};
use store_support::{PEER, conv, edit, envelope, open, post, row, store, text};
use uuid::Uuid;

fn page(store: &sc_chat::store::Store, id: Uuid, limit: u32) -> (Vec<Message>, bool) {
    let page = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit,
            },
        )
        .unwrap();
    (page.messages, page.more)
}

fn seqs(messages: &[Message]) -> Vec<i64> {
    messages.iter().filter_map(|message| message.seq).collect()
}

fn body(message: &Message) -> &str {
    match &message.body {
        MessageBody::Text(text) => &text.text,
        _ => "",
    }
}

#[test]
fn sealed_rows_stay_locked_until_their_key_opens_them() {
    let store = store();
    let id = conv();
    let mut locked = row(
        id,
        1,
        PEER,
        MessageClass::Post,
        None,
        StoredContent::Sealed(vec![1; 40]),
    );
    locked.epoch = 3;
    store.put_messages(&[locked.clone()]).unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(messages[0].body, MessageBody::Locked);
    let waiting = store.sealed_messages(id, 3).unwrap();
    assert_eq!(waiting, vec![locked.clone()]);
    assert!(store.sealed_messages(id, 2).unwrap().is_empty());
    let mut opened = locked;
    opened.content = open(&envelope(proto::envelope::Body::Text(text("открылось"))));
    store.put_messages(&[opened]).unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(body(&messages[0]), "открылось");
    assert!(store.sealed_messages(id, 3).unwrap().is_empty());
}

#[test]
fn system_rows_and_server_deletes_render_as_such() {
    let store = store();
    let id = conv();
    let event = SystemEvent {
        kind: SystemKind::Ttl,
        actor: Some(PEER.into()),
        target: None,
        name: None,
        ttl_s: Some(86_400),
        until: None,
        track: None,
        role: None,
        on: None,
    };
    store
        .put_messages(&[
            row(
                id,
                1,
                "",
                MessageClass::System,
                None,
                StoredContent::System(event.clone()),
            ),
            post(id, 2, PEER, "будет удалено"),
        ])
        .unwrap();
    store
        .put_messages(&[row(
            id,
            2,
            PEER,
            MessageClass::Post,
            None,
            StoredContent::Deleted,
        )])
        .unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(messages[0].body, MessageBody::System(event));
    assert_eq!(messages[1].body, MessageBody::Deleted);
    let hits = sc_chat::search::Search::new(std::sync::Arc::new(store))
        .query(&sc_chat::SearchQuery {
            text: "удал".into(),
            conversation_id: None,
            limit: 5,
        })
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn unknown_envelopes_fall_back() {
    let store = store();
    let id = conv();
    store
        .put_messages(&[
            row(
                id,
                1,
                PEER,
                MessageClass::Post,
                None,
                StoredContent::Open(vec![0xff, 0x01]),
            ),
            row(
                id,
                2,
                PEER,
                MessageClass::Post,
                None,
                open(&proto::Envelope::default()),
            ),
        ])
        .unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(messages[0].body, MessageBody::Unknown);
    assert_eq!(messages[1].body, MessageBody::Unknown);
}

#[test]
fn hidden_history_is_dropped_and_not_taken_back() {
    let store = store();
    let id = conv();
    store
        .put_conversations(&[store_support::summary(
            id,
            sc_chat::ConversationKind::Direct,
        )])
        .unwrap();
    store
        .put_messages(&[
            post(id, 1, PEER, "старое"),
            post(id, 2, PEER, "тоже"),
            post(id, 3, PEER, "новое"),
        ])
        .unwrap();
    store.hide_before(id, 2).unwrap();
    store.put_messages(&[post(id, 1, PEER, "старое")]).unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(seqs(&messages), vec![3]);
}

#[test]
fn sync_state_round_trips() {
    let store = store();
    assert_eq!(store.sync_state().unwrap(), SyncState::default());
    let state = SyncState {
        pos: 42,
        inc: Some(Uuid::new_v4()),
    };
    store.set_sync_state(state).unwrap();
    assert_eq!(store.sync_state().unwrap(), state);
    store
        .set_sync_state(SyncState { pos: 43, inc: None })
        .unwrap();
    assert_eq!(
        store.sync_state().unwrap(),
        SyncState { pos: 43, inc: None }
    );
}

fn deleted_marker(id: Uuid, seq: i64, target: i64) -> sc_chat::store::StoredMessage {
    let event = SystemEvent {
        kind: SystemKind::Deleted,
        actor: Some(PEER.into()),
        target: None,
        name: None,
        ttl_s: None,
        until: None,
        track: None,
        role: None,
        on: None,
    };
    row(
        id,
        seq,
        PEER,
        MessageClass::System,
        Some(target),
        StoredContent::System(event),
    )
}

#[test]
fn a_deleted_marker_scrubs_its_target_and_the_target_edits() {
    let store = store();
    let id = conv();
    store
        .put_messages(&[
            post(id, 1, PEER, "секретный план"),
            edit(id, 2, PEER, 1, "секретный план изменён"),
            post(id, 3, PEER, "остаётся"),
        ])
        .unwrap();
    store.put_messages(&[deleted_marker(id, 4, 1)]).unwrap();
    let (messages, _) = page(&store, id, 10);
    assert_eq!(messages[0].body, MessageBody::Deleted);
    assert_eq!(messages[0].edited_at, None);
    assert_eq!(body(&messages[1]), "остаётся");
    let search = sc_chat::search::Search::new(std::sync::Arc::new(store));
    let hits = search
        .query(&sc_chat::SearchQuery {
            text: "план".into(),
            conversation_id: None,
            limit: 10,
        })
        .unwrap();
    assert!(hits.is_empty());
}
