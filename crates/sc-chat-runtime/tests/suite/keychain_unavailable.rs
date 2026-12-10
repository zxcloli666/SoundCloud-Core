use crate::support;

use sc_chat::{ChatPhase, KeyName, KeyStore};
use sc_chat_runtime::Runtime;
use support::{Kit, Os, phase};
use tokio::sync::watch;

const FLOOR: std::ops::RangeInclusive<u64> = 1_600..=2_000;

async fn unavailable(kit: &Kit) -> (Runtime, watch::Receiver<sc_chat_runtime::Status>) {
    kit.vault.set_os(Os::Broken);
    let runtime = kit.start();
    let mut status = runtime.status();
    kit.clock
        .pass("the quiet first retry", |ms| (1_600..=2_400).contains(&ms))
        .await;
    phase(&mut status, ChatPhase::KeychainUnavailable).await;
    (runtime, status)
}

async fn pass_the_wait(kit: &Kit) {
    kit.clock.pass("the floor", |ms| FLOOR.contains(&ms)).await;
    kit.clock.pass("the rest of the wait", |_| true).await;
}

#[tokio::test]
async fn an_unavailable_keychain_shows_its_phase_and_retries_on_its_own() {
    let kit = Kit::signed_in();
    let (_runtime, mut status) = unavailable(&kit).await;
    assert!(!status.borrow().chat.online);
    assert_eq!(kit.vault.asks(), 2);

    pass_the_wait(&kit).await;
    kit.vault
        .until("a retry without the user", |vault| vault.asks() == 3)
        .await;
    kit.clock
        .napping("parked again", |ms| FLOOR.contains(&ms))
        .await;
    assert_eq!(status.borrow().chat.phase, ChatPhase::KeychainUnavailable);

    kit.vault.set_os(Os::Works);
    kit.script_ready();
    pass_the_wait(&kit).await;
    phase(&mut status, ChatPhase::Ready).await;
}

#[tokio::test]
async fn the_phase_stays_unavailable_across_attempts() {
    let kit = Kit::signed_in();
    let (_runtime, mut status) = unavailable(&kit).await;
    status.borrow_and_update();

    pass_the_wait(&kit).await;
    kit.vault
        .until("the next attempt", |vault| vault.asks() == 3)
        .await;
    kit.clock
        .napping("parked again", |ms| FLOOR.contains(&ms))
        .await;

    assert!(!status.has_changed().unwrap());
    assert_eq!(status.borrow().chat.phase, ChatPhase::KeychainUnavailable);
}

#[tokio::test]
async fn an_app_that_retries_in_a_loop_reaches_the_keychain_once_per_floor() {
    let kit = Kit::signed_in();
    let (runtime, _status) = unavailable(&kit).await;
    kit.clock
        .napping("the floor", |ms| FLOOR.contains(&ms))
        .await;

    for _ in 0..100 {
        runtime.retry_keychain();
    }
    assert_eq!(kit.vault.asks(), 2);

    kit.clock.pass("the floor", |ms| FLOOR.contains(&ms)).await;
    kit.clock
        .napping("the next floor", |ms| FLOOR.contains(&ms))
        .await;
    assert_eq!(kit.vault.asks(), 3);
}

#[tokio::test]
async fn retry_keychain_cuts_a_long_wait_down_to_the_floor() {
    let kit = Kit::signed_in();
    let (runtime, mut status) = unavailable(&kit).await;
    kit.clock.pass("the floor", |ms| FLOOR.contains(&ms)).await;
    kit.clock.napping("the rest of the wait", |_| true).await;

    kit.vault.set_os(Os::Works);
    kit.script_ready();
    runtime.retry_keychain();

    phase(&mut status, ChatPhase::Ready).await;
}

#[tokio::test]
async fn a_retry_during_a_try_is_ignored() {
    let kit = Kit::signed_in();
    let (runtime, _status) = unavailable(&kit).await;
    let runtime = std::sync::Arc::new(runtime);
    let retrier = std::sync::Arc::downgrade(&runtime);
    kit.vault.on_ask(move || {
        if let Some(runtime) = retrier.upgrade() {
            runtime.retry_keychain();
        }
    });

    pass_the_wait(&kit).await;
    kit.vault
        .until("the next attempt", |vault| vault.asks() == 3)
        .await;
    kit.clock.pass("the floor", |ms| FLOOR.contains(&ms)).await;

    kit.clock
        .napping("the rest is still waited", |_| true)
        .await;
    assert_eq!(kit.vault.asks(), 3);
}

#[tokio::test]
async fn a_failure_after_the_keychain_heals_shows_its_own_phase() {
    let kit = Kit::signed_in();
    let (_runtime, mut status) = unavailable(&kit).await;
    kit.vault.set_os(Os::Works);
    kit.vault.save(KeyName::Database, &[1; 32]).unwrap();
    std::fs::create_dir_all(&kit.dir).unwrap();
    std::fs::write(kit.dir.join("chat.db"), b"this is not sqlite at all").unwrap();

    pass_the_wait(&kit).await;

    phase(&mut status, ChatPhase::Starting).await;
}
