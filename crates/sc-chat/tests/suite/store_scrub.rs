use crate::store_support;

use std::sync::Arc;

use hmac::{Hmac, Mac};
use sha2::Sha256;

use sc_chat::crypto::Ck;
use sc_chat::sc_chat_wire::proto::{self, envelope::Body};
use sc_chat::search::Search;
use sc_chat::store::{COMPACTION_GAP_MS, Store, StoredContent};
use sc_chat::{HistoryQuery, MessageBody, MessageClass, SearchQuery};
use store_support::{MemoryKeys, PEER, TempDir, conv, edit, envelope, open, post, row};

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

#[test]
fn purge_scrubs_the_database_and_wal_files() {
    let dir = TempDir::new("purge");
    let path = dir.file("chat.db");
    let keys = MemoryKeys::default();
    let store = Arc::new(Store::open_keyed(&path, &keys).unwrap());
    let id = conv();
    let marker = "уникальная-фраза ".repeat(40);
    store.put_messages(&[post(id, 1, PEER, &marker)]).unwrap();
    store.put_ck(id, 0, &Ck::from_bytes([5; 32])).unwrap();
    let (body, ck): (Vec<u8>, Vec<u8>) = {
        let conn = store.conn().unwrap();
        let body = conn
            .query_row("SELECT body FROM messages", [], |row| row.get(0))
            .unwrap();
        let ck = conn
            .query_row("SELECT ck FROM conversation_keys", [], |row| row.get(0))
            .unwrap();
        (body, ck)
    };
    let probes = [&body[body.len() / 2..body.len() / 2 + 32], &ck[..32]];
    for probe in probes {
        assert!(on_disk(&path, probe));
    }
    let tokens = tokens(&store.keys().search, "уникальная");
    assert!(
        tokens
            .iter()
            .any(|token| on_disk(&path, &token.as_bytes()[4..]))
    );

    store.purge_conversations(&[id]).unwrap();

    drop(store);
    for probe in probes {
        assert!(!on_disk(&path, probe));
    }
    for token in &tokens {
        assert!(!on_disk(&path, &token.as_bytes()[4..]));
    }
}

#[test]
fn deleted_bodies_and_their_edits_leave_the_disk() {
    let dir = TempDir::new("deleted");
    let path = dir.file("chat.db");
    let keys = MemoryKeys::default();
    let store = Arc::new(Store::open_keyed(&path, &keys).unwrap());
    let id = conv();
    store
        .put_messages(&[
            post(id, 1, PEER, &"сервер-стёр ".repeat(30)),
            post(id, 2, PEER, &"сам-удалил ".repeat(30)),
            edit(id, 3, PEER, 2, &"правка-ушла ".repeat(30)),
        ])
        .unwrap();
    let probes: Vec<Vec<u8>> = [1, 2, 3]
        .iter()
        .map(|seq| body_probe(&store, *seq))
        .collect();
    for probe in &probes {
        assert!(on_disk(&path, probe));
    }

    let redacted = row(
        id,
        1,
        PEER,
        MessageClass::Post,
        None,
        StoredContent::Deleted,
    );
    let delete = row(
        id,
        4,
        PEER,
        MessageClass::Edit,
        Some(2),
        open(&envelope(Body::Delete(proto::Delete { target: 2 }))),
    );
    store.put_messages(&[redacted, delete]).unwrap();

    for probe in &probes {
        assert!(!on_disk(&path, probe));
    }
    for word in ["сервер", "сам", "правка"] {
        for token in tokens(&store.keys().search, word) {
            assert!(!on_disk(&path, &token.as_bytes()[4..]));
        }
    }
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
    let bodies: Vec<_> = page.messages.iter().map(|message| &message.body).collect();
    assert_eq!(bodies, vec![&MessageBody::Deleted, &MessageBody::Deleted]);
}

#[test]
fn expiry_scrubs_the_body_at_once_and_the_index_within_a_minute() {
    let dir = TempDir::new("expiry");
    let path = dir.file("chat.db");
    let keys = MemoryKeys::default();
    let store = Arc::new(Store::open_keyed(&path, &keys).unwrap());
    let id = conv();
    let mut first = post(id, 1, PEER, &"первая-тайна ".repeat(30));
    first.expires_at = Some(1_000);
    let mut second = post(id, 2, PEER, &"вторая-тайна ".repeat(30));
    second.expires_at = Some(20_000);
    store.put_messages(&[first, second]).unwrap();
    let first_body = body_probe(&store, 1);
    let second_body = body_probe(&store, 2);
    let first_tokens = tokens(&store.keys().search, "первая");
    let second_tokens = tokens(&store.keys().search, "вторая");
    let indexed = |tokens: &[String]| {
        tokens
            .iter()
            .any(|token| on_disk(&path, &token.as_bytes()[4..]))
    };
    assert!(indexed(&first_tokens) && indexed(&second_tokens));

    assert_eq!(store.purge_expired(1_000).unwrap().len(), 1);
    assert!(!on_disk(&path, &first_body));
    assert!(!indexed(&first_tokens));

    assert_eq!(store.purge_expired(20_000).unwrap().len(), 1);
    assert!(!on_disk(&path, &second_body));
    assert!(indexed(&second_tokens));
    assert!(
        store
            .purge_expired(1_000 + COMPACTION_GAP_MS - 1)
            .unwrap()
            .is_empty()
    );
    assert!(indexed(&second_tokens));

    assert!(
        store
            .purge_expired(1_000 + COMPACTION_GAP_MS)
            .unwrap()
            .is_empty()
    );
    assert!(!indexed(&second_tokens));
    assert_eq!(hits(&store, "вторая"), 0);
}

fn body_probe(store: &Store, seq: i64) -> Vec<u8> {
    let body: Vec<u8> = store
        .conn()
        .unwrap()
        .query_row("SELECT body FROM messages WHERE seq = ?1", [seq], |row| {
            row.get(0)
        })
        .unwrap();
    body[body.len() / 2..body.len() / 2 + 32].to_vec()
}

fn tokens(key: &[u8; 32], word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    (2..=chars.len())
        .map(|len| {
            let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
            mac.update(chars[..len].iter().collect::<String>().as_bytes());
            mac.finalize().into_bytes()[..12]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
        .collect()
}

fn on_disk(path: &std::path::Path, probe: &[u8]) -> bool {
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    [path.to_path_buf(), wal.into()].iter().any(|file| {
        std::fs::read(file)
            .map(|bytes| bytes.windows(probe.len()).any(|window| window == probe))
            .unwrap_or(false)
    })
}
