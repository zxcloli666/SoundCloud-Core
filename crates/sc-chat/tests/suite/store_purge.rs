use crate::store_support;

use std::sync::Arc;

use sc_chat::crypto::Ck;
use sc_chat::outbox::{Outbox, OutboxItem};
use sc_chat::search::Search;
use sc_chat::store::{Store, StoredContent};
use sc_chat::{
    ConversationKind, EmbedsQuery, GoneMessage, HistoryQuery, Member, MemberRole, MemberState,
    MessageClass, PeerMark, RichText, SearchQuery, SystemEvent, SystemKind, UserRef,
};
use store_support::{PEER, conv, count, edit, post, post_with_track, react, row, store, summary};
use uuid::Uuid;

const PER_CONVERSATION: [&str; 8] = [
    "SELECT count(*) FROM messages WHERE conversation_id = ?1",
    "SELECT count(*) FROM message_embeds WHERE conversation_id = ?1",
    "SELECT count(*) FROM members WHERE conversation_id = ?1",
    "SELECT count(*) FROM marks WHERE conversation_id = ?1",
    "SELECT count(*) FROM conversation_keys WHERE conversation_id = ?1",
    "SELECT count(*) FROM drafts WHERE conversation_id = ?1",
    "SELECT count(*) FROM outbox WHERE conversation_id = ?1",
    "SELECT count(*) FROM conversations WHERE id = ?1",
];

fn hits(store: &Arc<Store>, text: &str) -> usize {
    Search::new(store.clone())
        .query(&SearchQuery {
            text: text.into(),
            conversation_id: None,
            limit: 50,
        })
        .unwrap()
        .len()
}

fn fill(store: &Arc<Store>, id: uuid::Uuid) {
    store
        .put_conversations(&[summary(id, ConversationKind::Group)])
        .unwrap();
    store
        .put_members(
            id,
            &[Member {
                user: UserRef {
                    id: PEER.into(),
                    name: "Peer".into(),
                    avatar_url: None,
                    permalink: None,
                },
                role: MemberRole::Owner,
                state: MemberState::Active,
                accepted: true,
                joined_seq: 0,
                invited_by: None,
            }],
        )
        .unwrap();
    store
        .put_marks(
            id,
            &[PeerMark {
                user_id: PEER.into(),
                read_seq: 2,
                delivered_seq: 3,
            }],
        )
        .unwrap();
    let system = SystemEvent {
        kind: SystemKind::Joined,
        actor: Some(PEER.into()),
        target: None,
        name: None,
        ttl_s: None,
        until: None,
        track: None,
        role: None,
        on: None,
    };
    store
        .put_messages(&[
            post(id, 1, PEER, "секретный план"),
            post_with_track(id, 2, "трек", "Nightcall"),
            edit(id, 3, PEER, 1, "секретный план изменён"),
            react(id, 4, PEER, 2, "🔥", true),
            row(
                id,
                5,
                PEER,
                MessageClass::Post,
                None,
                StoredContent::Sealed(vec![7; 64]),
            ),
            row(
                id,
                6,
                "",
                MessageClass::System,
                None,
                StoredContent::System(system),
            ),
        ])
        .unwrap();
    store.put_ck(id, 0, &Ck::from_bytes([3; 32])).unwrap();
    store
        .save_draft(
            id,
            Some(&RichText {
                text: "черновик".into(),
                spans: vec![],
            }),
        )
        .unwrap();
    Outbox::new(store.clone())
        .push(OutboxItem {
            client_id: Uuid::new_v4(),
            conversation_id: id,
            class: MessageClass::Post,
            target_seq: None,
            envelope: vec![1, 2, 3],
            created_at: 10,
            attempts: 0,
            next_at: 10,
        })
        .unwrap();
}

#[test]
fn purge_leaves_no_row_fts_entry_or_cached_key() {
    let store = Arc::new(store());
    let id = conv();
    let kept = conv();
    fill(&store, id);
    fill(&store, kept);
    for sql in PER_CONVERSATION {
        assert!(count(&store, sql, id) > 0, "{sql}");
    }
    assert_eq!(hits(&store, "секрет"), 2);
    assert_eq!(hits(&store, "nightcall"), 2);

    let only_there = UserRef {
        id: "777".into(),
        name: "Только тут".into(),
        avatar_url: None,
        permalink: None,
    };
    let mut direct = summary(id, ConversationKind::Direct);
    direct.peer = Some(only_there.clone());
    store.put_conversations(&[direct]).unwrap();
    assert_eq!(store.users(&["777".into()]).unwrap(), vec![only_there]);

    store.purge_conversations(&[id]).unwrap();

    for sql in PER_CONVERSATION {
        assert_eq!(count(&store, sql, id), 0, "{sql}");
        assert!(count(&store, sql, kept) > 0, "{sql}");
    }
    assert!(store.users(&["777".into()]).unwrap().is_empty());
    assert_eq!(store.users(&[PEER.into()]).unwrap().len(), 1);
    assert_eq!(hits(&store, "секрет"), 1);
    assert_eq!(hits(&store, "nightcall"), 1);
    assert!(store.ck(id, 0).unwrap().is_none());
    assert!(store.draft(id).unwrap().is_none());
    assert!(store.conversation(id).unwrap().is_none());
    assert_eq!(store.ck(kept, 0).unwrap().unwrap().as_bytes(), &[3; 32]);
}

#[test]
fn gone_messages_drop_their_index_embeds_and_modifiers() {
    let store = Arc::new(store());
    let id = conv();
    fill(&store, id);
    store
        .purge_messages(&[
            GoneMessage {
                conversation_id: id,
                seq: 1,
            },
            GoneMessage {
                conversation_id: id,
                seq: 2,
            },
        ])
        .unwrap();
    assert_eq!(hits(&store, "секрет"), 0);
    assert_eq!(hits(&store, "nightcall"), 0);
    let embeds = store
        .embeds(
            id,
            &EmbedsQuery {
                kinds: vec![],
                before: None,
                before_position: None,
                limit: 10,
            },
        )
        .unwrap();
    assert!(embeds.items.is_empty());
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM messages WHERE conversation_id = ?1 AND seq IN (1, 2, 3, 4)",
            id
        ),
        0
    );
    let page = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 50,
            },
        )
        .unwrap();
    let seqs: Vec<_> = page.messages.iter().map(|message| message.seq).collect();
    assert_eq!(seqs, vec![Some(5), Some(6)]);
}

#[test]
fn a_message_deleted_for_me_stays_gone_when_history_brings_it_back() {
    let store = Arc::new(store());
    let id = conv();
    store
        .put_messages(&[post(id, 1, PEER, "секрет"), post(id, 2, PEER, "видно")])
        .unwrap();
    let hidden = GoneMessage {
        conversation_id: id,
        seq: 1,
    };
    store.hide_messages(&[hidden]).unwrap();
    store
        .put_messages(&[
            post(id, 1, PEER, "секрет"),
            edit(id, 3, PEER, 1, "секрет поправлен"),
            react(id, 4, PEER, 1, "🔥", true),
        ])
        .unwrap();
    assert_eq!(hits(&store, "секрет"), 0);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM messages WHERE conversation_id = ?1 AND seq IN (1, 3, 4)",
            id
        ),
        0
    );
    let page = store
        .messages(
            id,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 50,
            },
        )
        .unwrap();
    let seqs: Vec<_> = page.messages.iter().map(|message| message.seq).collect();
    assert_eq!(seqs, vec![Some(2)]);
    store.purge_conversations(&[id]).unwrap();
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM hidden_messages WHERE conversation_id = ?1",
            id
        ),
        0
    );
}

#[test]
fn wipe_empties_the_store_and_keeps_it_usable() {
    let store = Arc::new(store());
    let id = conv();
    fill(&store, id);
    store.wipe().unwrap();
    for sql in PER_CONVERSATION {
        assert_eq!(count(&store, sql, id), 0, "{sql}");
    }
    assert_eq!(hits(&store, "секрет"), 0);
    assert!(store.me().unwrap().is_none());
    store
        .put_messages(&[post(id, 1, PEER, "снова тут")])
        .unwrap();
    assert_eq!(hits(&store, "снова"), 1);
}
