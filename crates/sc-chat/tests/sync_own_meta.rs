mod room_support;
mod store_support;

use room_support::{
    R, X, Y, carried_backdrop, conversation_gets, conversation_path, joined, live, meta_message,
    room_meta, room_view,
};
use sc_chat::MessageClass;
use sc_chat::envelope::{self, Content};
use sc_chat::outbox::{Outbox, OutboxItem};
use sc_chat::sc_chat_wire::prost::Message;
use sc_chat::testkit::START_MS;
use sc_chat::testkit::real::real;
use uuid::Uuid;

const SENT: Uuid = Uuid::from_u128(0x5e);

#[tokio::test]
async fn an_own_meta_waiting_to_send_is_not_undone_by_the_older_server_meta() {
    let rig = real(&[]);
    rig.serve_keys(R, &[1]);
    joined(&rig, room_view(Some(&room_meta(Some(X))), 1)).await;
    assert_eq!(carried_backdrop(&rig), Some(Uuid::from_u128(X)));

    let store = rig.engine.store().clone();
    let mine = room_meta(Some(Y));
    store.keep_sent_meta(R, &mine).unwrap();
    let outbox = Outbox::new(store.clone());
    let envelope = envelope::encode(&Content::Meta(Box::new(mine))).unwrap();
    outbox
        .push(OutboxItem {
            client_id: SENT,
            conversation_id: R,
            class: MessageClass::Meta,
            target_seq: None,
            envelope: envelope.encode_to_vec(),
            created_at: START_MS,
            attempts: 0,
            next_at: i64::MAX,
        })
        .unwrap();

    let older = room_view(Some(&room_meta(Some(X))), 1);
    rig.server.json("GET", &conversation_path(), older.clone());
    live(&rig, 2, 5, vec![meta_message(5, &room_meta(Some(X)))]).await;
    assert_eq!(conversation_gets(&rig), 2);
    assert_eq!(carried_backdrop(&rig), Some(Uuid::from_u128(Y)));

    outbox.sent(SENT, 6, START_MS + 6_000, None).unwrap();
    rig.server.json("GET", &conversation_path(), older);
    live(&rig, 3, 7, vec![meta_message(7, &room_meta(Some(X)))]).await;
    assert_eq!(conversation_gets(&rig), 3);
    assert_eq!(carried_backdrop(&rig), Some(Uuid::from_u128(X)));
}
