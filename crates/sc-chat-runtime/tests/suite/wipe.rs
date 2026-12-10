use crate::support;

use sc_chat::testkit::ME;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ChatPhase, HistoryGate};
use support::{Kit, phase, settings, until};

#[tokio::test]
async fn a_wipe_leaves_nothing_behind() {
    let kit = Kit::signed_in();
    kit.script_ready();
    kit.server.json("GET", "/chat/settings", settings(&["300"]));
    let runtime = kit.start();
    let mut status = runtime.status();
    until(&mut status, "ready with the blocked list", |now| {
        now.chat.phase == ChatPhase::Ready && !now.blocked.is_empty()
    })
    .await;
    let conversation = uuid::Uuid::new_v4();
    runtime
        .ready()
        .unwrap()
        .store
        .put_conversations(&[summary(conversation, 3)])
        .unwrap();

    kit.sign_out();
    let out = phase(&mut status, ChatPhase::SignedOut).await;

    assert_eq!(out.chat.user_id, None);
    assert_eq!(out.chat.device_id, None);
    assert_eq!(out.config, None);
    assert_eq!(out.device_limit, None);
    assert!(out.blocked.is_empty());
    assert_eq!(out.chat.history, HistoryGate::default());
    assert_eq!(
        (out.chat.unread, out.chat.mentions, out.chat.requests),
        (0, 0, 0)
    );
    assert!(runtime.ready().is_err());
    kit.vault
        .until("the keys are gone", |vault| vault.names().is_empty())
        .await;
    assert!(
        kit.database_files()
            .iter()
            .all(|name| !name.contains(".orphan-")),
        "{:?}",
        kit.database_files()
    );

    kit.script_ready();
    kit.sign_in("next-session");
    phase(&mut status, ChatPhase::Ready).await;
    let store = runtime.ready().unwrap().store.clone();
    assert_eq!(store.conversation(conversation).unwrap(), None);
    assert_eq!(store.me().unwrap().as_deref(), Some(ME));
}

#[tokio::test]
async fn a_second_runtime_in_the_same_process_starts_clean() {
    let first = Kit::signed_in();
    first.script_ready();
    let runtime = first.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    let second = Kit::new();
    let other = second.start();
    let fresh = other.status().borrow().clone();

    assert_eq!(fresh.chat.phase, ChatPhase::Off);
    assert_eq!(fresh.chat.user_id, None);
    assert_eq!(fresh.config, None);
    assert_eq!(fresh.device_limit, None);
    assert!(fresh.blocked.is_empty());
    assert!(other.core().is_none());
}
