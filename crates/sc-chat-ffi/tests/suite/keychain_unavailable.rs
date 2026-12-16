use crate::fake;
use crate::support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fake::{HeldClock, Phone, TOKEN, World};
use sc_chat::testkit::START_MS;
use sc_chat::{ChatPhase, KeyName, Tier};
use sc_chat_ffi::ChatKeys;
use support::{Rig, until};

async fn unavailable() -> (Rig, Arc<HeldClock>) {
    let clock = Arc::new(HeldClock::at(START_MS));
    let rig = Rig::with_clock(clock.clone());
    rig.keys.break_down(true);
    rig.client.set_session(Some("session".into()));
    clock
        .pass("the quiet first retry", |ms| (1_600..=2_400).contains(&ms))
        .await;
    until("the keychain unavailable phase", || {
        rig.client.status().phase == ChatPhase::KeychainUnavailable
    })
    .await;
    (rig, clock)
}

async fn next_retry(clock: &HeldClock) {
    clock.pass("the floor", |ms| ms == 2_000).await;
    clock.pass("the backoff", |_| true).await;
}

#[tokio::test]
async fn an_unavailable_keychain_shows_its_phase_and_retries_on_its_own() {
    let (rig, clock) = unavailable().await;
    assert!(!rig.client.status().online);
    let asked = rig.keys.calls();
    next_retry(&clock).await;
    until("a retry without the user", || rig.keys.calls() > asked).await;
    assert_eq!(rig.client.status().phase, ChatPhase::KeychainUnavailable);

    rig.keys.break_down(false);
    next_retry(&clock).await;
    until("the store opens", || rig.dir.join("chat.db").exists()).await;
    until("the config call goes out", || rig.transport.requests() > 0).await;
    assert_ne!(rig.client.status().phase, ChatPhase::KeychainUnavailable);
}

#[tokio::test]
async fn the_phase_stays_unavailable_across_attempts() {
    let (rig, clock) = unavailable().await;
    let before = rig.events.phases().len();
    let asked = rig.keys.calls();
    next_retry(&clock).await;
    until("a retry without the user", || rig.keys.calls() > asked).await;
    clock.napping("the next floor", |ms| ms == 2_000).await;

    assert_eq!(rig.events.phases()[before..], []);
    assert_eq!(rig.client.status().phase, ChatPhase::KeychainUnavailable);
}

async fn held_unavailable(world: &World) -> Phone {
    world.keys.break_down(true);
    let phone = world.phone();
    phone.sign_in(TOKEN).await;
    world
        .clock
        .pass("the quiet first retry", |ms| (1_600..=2_400).contains(&ms))
        .await;
    phone.phases.phase(ChatPhase::KeychainUnavailable).await;
    phone
}

#[tokio::test]
async fn an_app_that_retries_in_a_loop_reaches_the_keychain_once_per_floor() {
    let world = World::new(Vec::new());
    let phone = held_unavailable(&world).await;
    world.clock.napping("the floor", |ms| ms == 2_000).await;
    let asked = world.keys.calls();

    for _ in 0..50 {
        phone.client.retry_keychain();
    }
    assert_eq!(world.keys.calls(), asked);

    world.clock.pass("the floor", |ms| ms == 2_000).await;
    world
        .clock
        .napping("the next floor", |ms| ms == 2_000)
        .await;
    assert_eq!(world.keys.calls(), asked + 1);
}

#[tokio::test]
async fn retry_keychain_cuts_a_long_wait_down_to_the_floor() {
    let world = World::new(Vec::new());
    let phone = held_unavailable(&world).await;
    world.clock.pass("the floor", |ms| ms == 2_000).await;
    world
        .clock
        .napping("the long part of the wait", |_| true)
        .await;
    let asked = world.keys.calls();
    world.keys.break_down(false);

    phone.client.retry_keychain();

    until("the store opens", || world.dir.join("chat.db").exists()).await;
    assert!(world.keys.calls() > asked);
}

#[tokio::test]
async fn a_retry_during_a_try_is_ignored() {
    let (rig, clock) = unavailable().await;
    let keys = Arc::downgrade(&rig.keys);
    let client = Arc::downgrade(&rig.client);
    let once = AtomicBool::new(false);
    rig.keys.on_ask(move || {
        if once.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(keys) = keys.upgrade() {
            keys.break_down(false);
        }
        if let Some(client) = client.upgrade() {
            client.retry_keychain();
        }
    });

    next_retry(&clock).await;
    until("the config call goes out", || rig.transport.requests() > 0).await;
    clock
        .napping("the retry wait after config failed", |_| true)
        .await;

    assert_eq!(rig.transport.tiers_seen(), [Tier::Direct, Tier::Relay]);
}

#[tokio::test]
async fn a_failure_after_the_keychain_heals_shows_its_own_phase() {
    let (rig, clock) = unavailable().await;
    rig.keys.break_down(false);
    rig.keys.save(KeyName::Database, vec![1; 32]).unwrap();
    std::fs::write(rig.dir.join("chat.db"), b"this is not sqlite at all").unwrap();

    next_retry(&clock).await;
    until("the starting phase", || {
        rig.client.status().phase == ChatPhase::Starting
    })
    .await;
    assert_eq!(rig.transport.requests(), 0);
}
