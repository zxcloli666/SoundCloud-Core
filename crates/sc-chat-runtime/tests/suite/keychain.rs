use crate::support;

use std::sync::Arc;

use sc_chat::{ChatError, ChatPhase, KeyName, KeyStorage, KeyStore};
use sc_chat_runtime::{ResetPlan, Vault};
use support::{Kit, Os, phase, until};

#[tokio::test]
async fn a_denied_keychain_parks_the_chat_until_the_user_retries() {
    let kit = Kit::signed_in();
    kit.vault.set_os(Os::Denies);
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::KeychainDenied).await;
    assert_eq!(kit.vault.asks(), 1);

    runtime.network_changed();
    kit.foreground.send_replace(true);
    until(&mut status, "visible", |now| now.chat.visible).await;
    assert_eq!(kit.vault.asks(), 1);
    assert!(kit.server.calls().is_empty());

    status.borrow_and_update();
    runtime.retry_keychain();
    status.changed().await.unwrap();
    phase(&mut status, ChatPhase::KeychainDenied).await;
    assert_eq!(kit.vault.asks(), 2);

    kit.vault.set_os(Os::Works);
    kit.script_ready();
    runtime.retry_keychain();
    phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(kit.vault.names().len(), 4);
}

#[tokio::test]
async fn retry_keychain_does_nothing_outside_the_keychain_phases() {
    let kit = Kit::new();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::SignedOut).await;

    runtime.retry_keychain();

    assert_eq!(kit.vault.allows(), 0);
    assert_eq!(kit.vault.asks(), 0);
    assert_eq!(status.borrow().chat.phase, ChatPhase::SignedOut);
}

#[tokio::test]
async fn a_retry_from_the_denied_status_restarts() {
    let kit = Kit::signed_in();
    kit.vault.set_os(Os::Denies);
    kit.script_ready();
    let runtime = Arc::new(kit.start());
    let mut watcher = runtime.status();
    let vault = kit.vault.clone();
    let retrier = runtime.clone();
    let answered = tokio::spawn(async move {
        phase(&mut watcher, ChatPhase::KeychainDenied).await;
        vault.set_os(Os::Works);
        retrier.retry_keychain();
    });

    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;
    answered.await.unwrap();
    assert_eq!(kit.vault.allows(), 1);
    assert_eq!(kit.vault.names().len(), 4);
}

#[tokio::test]
async fn a_denied_keychain_moves_to_the_file_vault_when_the_os_store_breaks_and_fallback_is_allowed()
 {
    let kit = Kit::signed_in();
    kit.vault.set_os(Os::Denies);
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::KeychainDenied).await;
    assert_eq!(kit.vault.fallback_asks(), 0);

    kit.vault.set_os(Os::Broken);
    kit.vault.allow_fallback(true);
    runtime.retry_keychain();

    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(kit.vault.fallback_asks(), 1);
    assert_eq!(ready.chat.key_storage, KeyStorage::File);
    assert_eq!(ready.reset_plan, ResetPlan::File);
    assert_eq!(kit.vault.file_names(), 4);
}

#[tokio::test]
async fn a_broken_keychain_with_local_state_waits_instead_of_falling_back() {
    let kit = Kit::signed_in();
    kit.vault.set_os(Os::Broken);
    let runtime = kit.start();
    let mut status = runtime.status();

    kit.clock
        .pass("the quiet first retry", |ms| (1_600..=2_400).contains(&ms))
        .await;
    let waiting = phase(&mut status, ChatPhase::KeychainUnavailable).await;

    assert_eq!(kit.vault.fallback_asks(), 2);
    assert_eq!(waiting.chat.key_storage, KeyStorage::Os);
    assert!(kit.server.calls().is_empty());
}

#[tokio::test]
async fn a_refusal_while_ready_parks_until_retried() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    kit.vault.set_os(Os::Denies);
    assert_eq!(
        kit.vault.load(KeyName::DeviceId).err(),
        Some(ChatError::KeychainDenied)
    );
    phase(&mut status, ChatPhase::KeychainDenied).await;

    kit.vault.set_os(Os::Works);
    kit.script_ready();
    runtime.retry_keychain();
    phase(&mut status, ChatPhase::Ready).await;
}

#[tokio::test]
async fn a_stale_refusal_notification_does_not_restart_a_ready_runtime() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    kit.vault.refusals().notify_one();
    kit.foreground.send_replace(true);
    until(&mut status, "visible", |now| now.chat.visible).await;

    assert_eq!(status.borrow().chat.phase, ChatPhase::Ready);
    assert_eq!(kit.server.calls_to("GET", "/chat/config").len(), 1);
}
