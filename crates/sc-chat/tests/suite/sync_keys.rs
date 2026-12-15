use sc_chat::outbox::OutboxItem;
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::store::{StoredContent, StoredMessage, SyncState};
use sc_chat::sync::{Local, SyncOutcome};
use sc_chat::testkit::fixtures::{answer, card, device, entry, keys, post, summary, text, view};
use sc_chat::testkit::{DEVICE, PEER, PEER_DEVICE, START_MS, Step, ck_bytes, rig, seal_body};
use sc_chat::{
    ChatError, DEVICE_AGE_RULE_MS, HistoryQuery, MessageClass, MessagePreview, MessagesOrigin,
    PreviewKind, Tier,
};
use serde_json::json;
use uuid::Uuid;

const INC: Uuid = Uuid::from_u128(0x1c);
const A: Uuid = Uuid::from_u128(0xa);
const OTHER: Uuid = Uuid::from_u128(0xd9);

fn synced(rig: &sc_chat::testkit::Rig) {
    rig.local
        .set_sync_state(SyncState {
            pos: 1,
            inc: Some(INC),
        })
        .unwrap();
}

#[tokio::test]
async fn a_message_on_a_new_epoch_fetches_its_key_first() {
    let rig = rig();
    synced(&rig);
    rig.local.put_conversations(&[summary(A, 1)]).unwrap();
    rig.local.add_key(A, 1, ck_bytes(A, 1));
    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json(
        "POST",
        "/chat/sync",
        answer(2, INC, vec![entry(A, 2, vec![post(A, 2, 2, "rekeyed")])]),
    );
    rig.server.json("GET", &keys_path, keys(A, &[2]));

    assert_eq!(
        rig.engine.step(rig.engine.plan(Tier::Direct)).await,
        Ok(SyncOutcome::Changed)
    );

    assert_eq!(
        rig.server.calls_to("GET", &keys_path)[0].query,
        "from_epoch=2"
    );
    assert!(rig.local.has_key(A, 2));
    assert!(matches!(
        rig.local.stored(A)[0].content,
        StoredContent::Open(_)
    ));
}

#[tokio::test]
async fn locked_history_stays_sealed_until_the_gate_opens() {
    let rig = rig();
    synced(&rig);
    let created = START_MS - 3_600_000;
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, false, true)]),
    );
    let devices = rig.engine.devices().await.unwrap();
    assert!(devices[0].current);
    let gate = rig.engine.status().history;
    assert!(gate.locked);
    assert_eq!(gate.unlocks_at, Some(created + DEVICE_AGE_RULE_MS));

    rig.local.put_conversations(&[summary(A, 0)]).unwrap();
    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json(
        "POST",
        "/chat/sync",
        answer(2, INC, vec![entry(A, 1, vec![post(A, 1, 0, "old")])]),
    );
    rig.server.json("GET", &keys_path, json!([]));
    rig.server.json(
        "POST",
        "/chat/sync",
        answer(3, INC, vec![entry(A, 2, vec![post(A, 2, 0, "older")])]),
    );
    rig.engine
        .step(rig.engine.plan(Tier::Direct))
        .await
        .unwrap();
    rig.engine
        .step(rig.engine.plan(Tier::Direct))
        .await
        .unwrap();

    assert_eq!(rig.server.calls_to("GET", &keys_path).len(), 1);
    assert!(
        rig.local
            .stored(A)
            .iter()
            .all(|message| matches!(message.content, StoredContent::Sealed(_)))
    );

    let mut unlocked = answer(4, INC, vec![]);
    unlocked["devices"] = json!([device(DEVICE, created, true, true)]);
    rig.server.json("POST", "/chat/sync", unlocked);
    rig.server.json("GET", &keys_path, keys(A, &[0]));
    rig.events.clear();
    rig.engine
        .step(rig.engine.plan(Tier::Direct))
        .await
        .unwrap();

    assert!(!rig.engine.status().history.locked);
    assert_eq!(
        rig.server.calls_to("GET", &keys_path)[1].query,
        "from_epoch=0"
    );
    assert!(
        rig.local
            .stored(A)
            .iter()
            .all(|message| matches!(message.content, StoredContent::Open(_)))
    );
    let reopened = &rig.events.messages()[0];
    assert_eq!(reopened.origin, MessagesOrigin::History);
    assert_eq!(reopened.messages.len(), 2);
}

#[tokio::test]
async fn the_gate_opens_by_itself_after_seventy_two_hours() {
    let rig = rig();
    synced(&rig);
    let created = START_MS - 3_600_000;
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, false, true)]),
    );
    rig.engine.devices().await.unwrap();
    assert!(rig.engine.status().history.locked);

    rig.clock.advance(DEVICE_AGE_RULE_MS as u64);
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, false, true)]),
    );
    rig.engine.devices().await.unwrap();

    assert!(!rig.engine.status().history.locked);
}

#[tokio::test]
async fn a_new_device_alerts_older_devices_once() {
    let rig = rig();
    synced(&rig);
    let mine = START_MS - 10 * DEVICE_AGE_RULE_MS;
    let list = json!([
        device(DEVICE, mine, true, true),
        device(OTHER, START_MS - 60_000, false, false),
    ]);
    let mut first = answer(2, INC, vec![]);
    first["devices"] = list.clone();
    let mut again = answer(3, INC, vec![]);
    again["devices"] = list;
    rig.server.json("POST", "/chat/sync", first);
    rig.server.json("POST", "/chat/sync", again);

    rig.engine
        .step(rig.engine.plan(Tier::Direct))
        .await
        .unwrap();
    rig.engine
        .step(rig.engine.plan(Tier::Direct))
        .await
        .unwrap();

    let alerts = rig.events.devices();
    assert_eq!(alerts.len(), 1);
    let added = &alerts[0].device;
    assert_eq!(added.id, OTHER);
    assert!(added.actions.confirm && added.actions.not_me && added.actions.remove);
    assert!(!rig.engine.status().history.locked);
}

#[tokio::test]
async fn a_young_device_cannot_act_on_older_ones() {
    let rig = rig();
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([
            device(DEVICE, START_MS - 60_000, false, true),
            device(OTHER, START_MS - 10 * DEVICE_AGE_RULE_MS, true, false),
        ]),
    );
    let devices = rig.engine.devices().await.unwrap();
    let older = devices.iter().find(|device| device.id == OTHER).unwrap();
    assert!(!older.actions.confirm && !older.actions.not_me && !older.actions.remove);
    let me = devices.iter().find(|device| device.current).unwrap();
    assert!(me.actions.remove);
    assert!(rig.events.devices().is_empty());
}

fn sealed_row(conversation_id: Uuid, seq: i64, epoch: u32, body: &str) -> StoredMessage {
    StoredMessage {
        conversation_id,
        seq,
        client_id: Uuid::from_u128(0x8000 + seq as u128),
        sender: PEER.into(),
        sender_device: Some(PEER_DEVICE),
        class: MessageClass::Post,
        epoch,
        target_seq: None,
        ts: START_MS + seq * 1_000,
        expires_at: None,
        local_only: false,
        content: StoredContent::Sealed(seal_body(conversation_id, epoch, &text(body))),
    }
}

#[tokio::test]
async fn restart_after_gate_expired_unlocks_persisted_sealed_rows() {
    let rig = rig();
    synced(&rig);
    assert!(!rig.engine.status().history.locked);
    let mut chat = summary(A, 1);
    chat.history_locked = true;
    rig.local.put_conversations(&[chat]).unwrap();
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "persisted old")])
        .unwrap();
    let seasoned = START_MS - 10 * DEVICE_AGE_RULE_MS;
    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, seasoned, false, true)]),
    );
    rig.server.json("GET", &keys_path, keys(A, &[0]));

    rig.engine.devices().await.unwrap();

    assert!(!rig.engine.status().history.locked);
    assert!(!rig.local.summary(A).unwrap().history_locked);
    assert!(rig.local.has_key(A, 0));
    assert!(matches!(
        rig.local.stored(A)[0].content,
        StoredContent::Open(_)
    ));
    let reopened = rig.events.messages();
    assert_eq!(reopened.len(), 1);
    assert_eq!(reopened[0].origin, MessagesOrigin::History);
}

#[tokio::test]
async fn transient_failure_during_unlock_keeps_history_locked_until_retry_succeeds() {
    let rig = rig();
    synced(&rig);
    let created = START_MS - 3_600_000;
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, false, true)]),
    );
    rig.engine.devices().await.unwrap();
    assert!(rig.engine.status().history.locked);

    let mut chat = summary(A, 1);
    chat.history_locked = true;
    rig.local.put_conversations(&[chat]).unwrap();
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "waiting")])
        .unwrap();

    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, true, true)]),
    );
    rig.server
        .on("GET", &keys_path, Step::Fail(ChatError::Offline));

    assert_eq!(rig.engine.devices().await.err(), Some(ChatError::Offline));
    assert!(rig.engine.status().history.locked);
    assert!(rig.local.summary(A).unwrap().history_locked);
    assert!(matches!(
        rig.local.stored(A)[0].content,
        StoredContent::Sealed(_)
    ));

    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, created, true, true)]),
    );
    rig.server.json("GET", &keys_path, keys(A, &[0]));

    rig.engine.devices().await.unwrap();

    assert!(!rig.engine.status().history.locked);
    assert!(!rig.local.summary(A).unwrap().history_locked);
    assert!(matches!(
        rig.local.stored(A)[0].content,
        StoredContent::Open(_)
    ));
}

#[tokio::test]
async fn unlock_history_decrypts_more_than_twenty_conversations() {
    let rig = rig();
    synced(&rig);
    let ids: Vec<Uuid> = (1..=25u128).map(|i| Uuid::from_u128(0xa00 + i)).collect();
    for &id in &ids {
        let mut chat = summary(id, 1);
        chat.history_locked = true;
        rig.local.put_conversations(&[chat]).unwrap();
        rig.local
            .put_messages(&[sealed_row(id, 1, 0, "many")])
            .unwrap();
        rig.server.json(
            "GET",
            &format!("/chat/conversations/{id}/keys"),
            keys(id, &[0]),
        );
    }
    let seasoned = START_MS - 10 * DEVICE_AGE_RULE_MS;
    rig.server.json(
        "GET",
        "/chat/devices",
        json!([device(DEVICE, seasoned, false, true)]),
    );

    rig.engine.devices().await.unwrap();

    for id in ids {
        assert!(!rig.local.summary(id).unwrap().history_locked);
        assert!(matches!(
            rig.local.stored(id)[0].content,
            StoredContent::Open(_)
        ));
    }
}

#[tokio::test]
async fn reopen_refreshes_conversation_preview_and_emits_updated_summary() {
    let rig = rig();
    synced(&rig);
    let mut chat = summary(A, 1);
    chat.preview = Some(MessagePreview {
        seq: 1,
        sender: PEER.into(),
        kind: PreviewKind::Locked,
        text: String::new(),
        ts: START_MS + 1_000,
        expires_at: None,
    });
    rig.local.put_conversations(&[chat]).unwrap();
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "unlocked preview")])
        .unwrap();
    rig.server.json(
        "GET",
        &format!("/chat/conversations/{A}/keys"),
        keys(A, &[0]),
    );
    rig.events.clear();

    rig.engine.recover_sealed(A).await.unwrap();

    let saved = rig.local.summary(A).unwrap().preview.unwrap();
    assert_eq!(saved.kind, PreviewKind::Text);
    assert_eq!(saved.text, "unlocked preview");
    let emitted = rig
        .events
        .syncs()
        .into_iter()
        .flat_map(|event| event.conversations)
        .find(|summary| summary.id == A)
        .and_then(|summary| summary.preview)
        .unwrap();
    assert_eq!(emitted.kind, PreviewKind::Text);
    assert_eq!(emitted.text, "unlocked preview");
}

#[tokio::test]
async fn fetch_history_recovers_preexisting_sealed_rows() {
    let rig = rig();
    synced(&rig);
    rig.local.put_conversations(&[summary(A, 2)]).unwrap();
    rig.local.add_key(A, 1, ck_bytes(A, 1));
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "older sealed")])
        .unwrap();
    let history_path = format!("/chat/conversations/{A}/messages");
    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json(
        "GET",
        &history_path,
        json!({"messages": [post(A, 2, 1, "newer")], "more": false}),
    );
    rig.server.json("GET", &keys_path, keys(A, &[0]));

    let page = rig
        .engine
        .fetch_history(
            A,
            &HistoryQuery {
                before: None,
                after: None,
                limit: 50,
            },
        )
        .await
        .unwrap();

    assert_eq!(page.messages.len(), 2);
    assert_eq!(
        rig.server.calls_to("GET", &keys_path)[0].query,
        "from_epoch=0"
    );
    assert!(
        rig.local
            .stored(A)
            .iter()
            .all(|message| matches!(message.content, StoredContent::Open(_)))
    );
}

#[tokio::test]
async fn reconcile_recovers_persisted_sealed_rows() {
    let rig = rig();
    synced(&rig);
    rig.local.put_conversations(&[summary(A, 1)]).unwrap();
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "reconciled sealed")])
        .unwrap();
    let mut reset = answer(2, INC, vec![]);
    reset["reset"] = json!(true);
    rig.server.json("POST", "/chat/sync", reset);
    assert_eq!(
        rig.engine.step(rig.engine.plan(Tier::Direct)).await,
        Ok(SyncOutcome::Reset)
    );

    rig.server.json(
        "GET",
        "/chat/conversations",
        json!({"items": [view(A, 1)], "next_cursor": null}),
    );
    rig.server
        .json("GET", "/chat/users/200/card", card(PEER, "peer"));
    let keys_path = format!("/chat/conversations/{A}/keys");
    rig.server.json("GET", &keys_path, keys(A, &[0]));

    rig.engine.reconcile().await.unwrap();

    assert_eq!(
        rig.server.calls_to("GET", &keys_path)[0].query,
        "from_epoch=0"
    );
    assert!(matches!(
        rig.local.stored(A)[0].content,
        StoredContent::Open(_)
    ));
    assert_eq!(
        rig.local.summary(A).unwrap().preview.unwrap().text,
        "reconciled sealed"
    );
}

#[tokio::test]
async fn send_key_recovers_missing_sealed_epoch_while_sending() {
    let rig = rig();
    synced(&rig);
    rig.local.put_conversations(&[summary(A, 2)]).unwrap();
    rig.local.add_key(A, 1, ck_bytes(A, 1));
    rig.local
        .put_messages(&[sealed_row(A, 1, 0, "before send")])
        .unwrap();
    rig.local.queue(OutboxItem {
        client_id: Uuid::from_u128(0xc1),
        conversation_id: A,
        class: MessageClass::Post,
        target_seq: None,
        envelope: text("outbound").encode_to_vec(),
        created_at: START_MS,
        attempts: 0,
        next_at: START_MS,
    });
    let keys_path = format!("/chat/conversations/{A}/keys");
    let send_path = format!("/chat/conversations/{A}/messages");
    rig.server.json("GET", &keys_path, keys(A, &[0, 1]));
    rig.server.json(
        "POST",
        &send_path,
        json!({"seq": 3, "ts": START_MS + 3_000, "expires_at": null}),
    );

    assert_eq!(rig.engine.flush_outbox().await, Ok(1));

    assert_eq!(
        rig.server.calls_to("GET", &keys_path)[0].query,
        "from_epoch=0"
    );
    assert!(
        rig.local
            .stored(A)
            .iter()
            .all(|message| matches!(message.content, StoredContent::Open(_)))
    );
}
