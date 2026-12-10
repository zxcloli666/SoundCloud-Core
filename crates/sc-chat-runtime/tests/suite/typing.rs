use crate::support;

use std::sync::Arc;

use sc_chat::testkit::fixtures::{answer, entry, summary};
use sc_chat::testkit::{PEER, Step};
use sc_chat::{ChatError, CoreEvent, Events, TypingEvent};
use sc_chat_runtime::Runtime;
use serde_json::json;
use support::{Kit, device_view, until};
use uuid::Uuid;

const A: Uuid = Uuid::from_u128(0xa);
const B: Uuid = Uuid::from_u128(0xb);
const INC: Uuid = Uuid::from_u128(0x1c);

fn path(conversation_id: Uuid) -> String {
    format!("/chat/conversations/{conversation_id}/typing")
}

fn live(runtime: &Runtime, conversation_id: Uuid, users: &[&str]) {
    let events: Arc<dyn Events> = runtime.core().unwrap().sync.events().clone();
    events.emit(CoreEvent::Typing(TypingEvent {
        conversation_id,
        users: users.iter().map(|user| (*user).to_owned()).collect(),
    }));
}

#[tokio::test]
async fn outgoing_typing_goes_once_in_three_seconds_per_chat() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    for _ in 0..3 {
        kit.server.on("POST", &path(A), Step::Empty(204, vec![]));
    }
    kit.server.on("POST", &path(B), Step::Empty(204, vec![]));

    runtime.typing(A).await.unwrap();
    runtime.typing(A).await.unwrap();
    kit.clock.advance(2_999);
    runtime.typing(A).await.unwrap();
    assert_eq!(kit.calls("POST", &path(A)), 1);

    runtime.typing(B).await.unwrap();
    assert_eq!(kit.calls("POST", &path(B)), 1);

    kit.clock.advance(1);
    runtime.typing(A).await.unwrap();
    assert_eq!(kit.calls("POST", &path(A)), 2);
    runtime.typing(A).await.unwrap();
    assert_eq!(kit.calls("POST", &path(A)), 2);
}

#[tokio::test]
async fn a_typing_call_that_failed_does_not_hold_the_next_one_back() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    kit.server
        .on("POST", &path(A), Step::Fail(ChatError::Offline));
    kit.server.on("POST", &path(A), Step::Empty(204, vec![]));

    assert_eq!(runtime.typing(A).await.err(), Some(ChatError::Offline));
    runtime.typing(A).await.unwrap();

    assert_eq!(kit.calls("POST", &path(A)), 2);
}

#[tokio::test]
async fn typing_before_ready_is_refused_and_leaves_no_throttle() {
    let kit = Kit::new();
    let runtime = kit.start();

    assert_eq!(runtime.typing(A).await.err(), Some(ChatError::NotReady));
    assert_eq!(runtime.typing(A).await.err(), Some(ChatError::NotReady));
    assert_eq!(kit.calls("POST", &path(A)), 0);
}

#[tokio::test]
async fn a_live_typing_event_shows_for_six_seconds() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut status = runtime.status();

    live(&runtime, A, &[PEER]);
    until(&mut status, "typing shows", |now| {
        now.typing.contains_key(&A)
    })
    .await;
    assert_eq!(status.borrow().typing[&A], [PEER.to_owned()]);

    kit.clock.pass("the typing expiry", |ms| ms == 6_000).await;
    until(&mut status, "typing expires", |now| now.typing.is_empty()).await;
}

#[tokio::test]
async fn a_newer_typing_event_keeps_the_dots_until_its_own_six_seconds() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut status = runtime.status();

    live(&runtime, A, &[PEER]);
    kit.clock
        .napping("the first expiry", |ms| ms == 6_000)
        .await;
    kit.clock.advance(4_000);
    live(&runtime, A, &["300"]);
    until(&mut status, "the newer typers", |now| {
        now.typing
            .get(&A)
            .is_some_and(|users| users == &["300".to_owned()])
    })
    .await;
    kit.clock.count("both expiries wait", 6_000, 2).await;

    kit.clock.advance(2_000);
    kit.clock
        .count("only the second expiry is left", 6_000, 1)
        .await;
    assert!(status.borrow().typing.contains_key(&A));

    kit.clock.pass("the second expiry", |ms| ms == 6_000).await;
    until(&mut status, "typing expires", |now| now.typing.is_empty()).await;
}

#[tokio::test]
async fn an_event_without_typers_clears_at_once_and_each_chat_has_its_own_expiry() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut status = runtime.status();

    live(&runtime, A, &[PEER]);
    live(&runtime, B, &[PEER]);
    until(&mut status, "both show", |now| now.typing.len() == 2).await;
    live(&runtime, A, &[]);
    until(&mut status, "one clears", |now| {
        !now.typing.contains_key(&A) && now.typing.contains_key(&B)
    })
    .await;

    kit.clock.pass("the expiry", |ms| ms == 6_000).await;
    until(&mut status, "the rest expires", |now| now.typing.is_empty()).await;
}

#[tokio::test]
async fn an_open_thread_snapshot_carries_only_the_dots_that_have_not_expired() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut status = runtime.status();
    runtime
        .core()
        .unwrap()
        .store
        .put_conversations(&[summary(A, 1)])
        .unwrap();

    live(&runtime, A, &[PEER]);
    until(&mut status, "typing shows", |now| {
        now.typing.contains_key(&A)
    })
    .await;
    assert_eq!(runtime.open(A).await.unwrap().typing, [PEER.to_owned()]);

    kit.clock.pass("the expiry", |ms| ms == 6_000).await;
    until(&mut status, "typing expires", |now| now.typing.is_empty()).await;
    assert!(runtime.open(A).await.unwrap().typing.is_empty());
}

#[tokio::test]
async fn a_sign_out_forgets_the_dots_and_the_throttle() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let mut status = runtime.status();
    kit.server.on("POST", &path(A), Step::Empty(204, vec![]));
    runtime.typing(A).await.unwrap();
    live(&runtime, A, &[PEER]);
    until(&mut status, "typing shows", |now| {
        now.typing.contains_key(&A)
    })
    .await;

    runtime.log_out().await.unwrap();

    until(&mut status, "the dots go", |now| now.typing.is_empty()).await;
}

#[tokio::test]
async fn live_typing_from_the_server_reaches_the_status_for_the_focused_chat() {
    let kit = Kit::signed_in();
    kit.script_ready();
    kit.server
        .json("GET", "/chat/devices", json!([device_view()]));
    let devices = kit.held.hold("GET", "/chat/devices");
    let runtime = kit.start();
    let mut status = runtime.status();
    devices.reached().await;

    let core = runtime.core().unwrap();
    core.store.put_conversations(&[summary(A, 1)]).unwrap();
    core.store
        .set_sync_state(sc_chat::store::SyncState {
            pos: 1,
            inc: Some(INC),
        })
        .unwrap();
    kit.foreground.send_replace(true);
    runtime.set_focus(Some(A));
    until(&mut status, "visible", |now| now.chat.visible).await;
    let mut live = entry(A, 1, Vec::new());
    live["typing"] = json!([PEER]);
    kit.server
        .json("POST", "/chat/sync", answer(2, INC, vec![live]));
    devices.open();

    until(&mut status, "the server typing shows", |now| {
        now.typing.contains_key(&A)
    })
    .await;
    assert_eq!(status.borrow().typing[&A], [PEER.to_owned()]);
    kit.clock.pass("the expiry", |ms| ms == 6_000).await;
    until(&mut status, "typing expires", |now| now.typing.is_empty()).await;
}
