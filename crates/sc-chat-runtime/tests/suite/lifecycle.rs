use crate::support;

use std::sync::{Arc, Mutex};

use sc_chat::testkit::{DEVICE, ME, PEER};
use sc_chat::{ChatError, ChatPhase, KeyStorage};
use sc_chat_runtime::{ResetPlan, choose_plan};
use support::{Kit, TOKEN, phase, until};

#[tokio::test]
async fn a_runtime_without_a_session_is_signed_out() {
    let kit = Kit::new();
    let runtime = kit.start();
    let mut status = runtime.status();

    phase(&mut status, ChatPhase::SignedOut).await;

    assert!(kit.server.calls().is_empty());
    assert_eq!(kit.vault.asks(), 0);
    assert_eq!(runtime.ready().err(), Some(ChatError::NotReady));
}

#[tokio::test]
async fn a_session_walks_from_off_through_starting_and_ready_to_signed_out() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let config = kit.held.hold("GET", "/chat/config");
    let removed = kit.held.hold("DELETE", "/chat/devices/me");
    let runtime = kit.start();
    let mut status = runtime.status();
    assert_eq!(status.borrow_and_update().chat.phase, ChatPhase::Off);

    config.reached().await;
    let starting = phase(&mut status, ChatPhase::Starting).await;
    assert_eq!(starting.chat.device_id, None);
    assert_eq!(kit.vault.names().len(), 4);

    config.open();
    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(ready.chat.user_id.as_deref(), Some(ME));
    assert_eq!(ready.chat.device_id, Some(DEVICE));
    assert_eq!(ready.chat.key_storage, KeyStorage::Os);
    assert_eq!(ready.reset_plan, ResetPlan::InPlace);
    assert!(ready.config.as_ref().is_some_and(|config| config.enabled));
    assert!(runtime.ready().is_ok());
    let identity = runtime.api().identity().unwrap();
    assert_eq!(identity.session_id, TOKEN);

    kit.sign_out();
    let out = phase(&mut status, ChatPhase::SignedOut).await;
    assert_eq!(out.chat.user_id, None);
    assert_eq!(out.chat.device_id, None);
    assert_eq!(out.config, None);
    assert_eq!(
        out.reset_plan,
        choose_plan(false, cfg!(windows), KeyStorage::Os, false)
    );
    assert!(kit.vault.names().is_empty());
    assert!(runtime.ready().is_err());
    removed.reached().await;
    removed.open();
}

#[tokio::test]
async fn a_sign_out_as_the_config_lands_registers_no_device() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let config = kit.held.hold("GET", "/chat/config");
    let runtime = kit.start();
    let mut status = runtime.status();
    config.reached().await;

    kit.sign_out();
    config.open();

    let out = phase(&mut status, ChatPhase::SignedOut).await;
    assert_eq!(out.chat.device_id, None);
    assert_eq!(kit.calls("POST", "/chat/devices"), 0);
}

#[tokio::test]
async fn a_restart_the_attempt_already_saw_does_not_cut_it_short() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let config = kit.held.hold("GET", "/chat/config");
    let runtime = kit.start();
    let mut status = runtime.status();
    config.reached().await;

    runtime.restart();
    config.open();

    until(&mut status, "the device registered", |now| {
        now.chat.device_id == Some(DEVICE)
    })
    .await;
    assert_eq!(kit.calls("POST", "/chat/devices"), 1);
}

#[tokio::test]
async fn a_login_as_the_lifecycle_starts_brings_the_chat_up_once() {
    let kit = Kit::new();
    kit.script_ready();
    let synced = kit.held.hold("GET", "/chat/devices");
    let runtime = kit.start();
    let phases = Arc::new(Mutex::new(Vec::new()));
    let seen = phases.clone();
    runtime.observe(move |status| {
        let mut seen = seen.lock().unwrap();
        if seen.last() != Some(&status.chat.phase) {
            seen.push(status.chat.phase);
        }
    });

    kit.sign_in(TOKEN);
    synced.reached().await;

    assert_eq!(
        *phases.lock().unwrap(),
        [ChatPhase::Off, ChatPhase::Starting, ChatPhase::Ready]
    );
    assert_eq!(kit.calls("GET", "/chat/config"), 1);
    assert_eq!(kit.calls("POST", "/chat/devices"), 1);
}

#[tokio::test]
async fn the_foreground_watch_moves_the_visible_flag() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    kit.foreground.send_replace(true);
    until(&mut status, "visible", |now| now.chat.visible).await;
    kit.foreground.send_replace(false);
    until(&mut status, "hidden", |now| !now.chat.visible).await;
}

#[tokio::test]
async fn a_disabled_chat_stays_off_and_rechecks_within_the_hour() {
    let kit = Kit::signed_in();
    kit.server
        .json("GET", "/chat/config", support::config(false, Some(ME)));
    let runtime = kit.start();
    let mut status = runtime.status();

    until(&mut status, "off with a config", |now| {
        now.chat.phase == ChatPhase::Off && now.config.is_some()
    })
    .await;
    kit.clock
        .napping("the off recheck", |ms| {
            (3_600_000..=4_200_000).contains(&ms)
        })
        .await;
    assert_eq!(kit.calls("POST", "/chat/devices"), 0);
}

#[tokio::test]
async fn the_blocked_list_comes_with_ready_and_follows_local_changes() {
    let kit = Kit::signed_in();
    kit.script_ready();
    kit.server
        .json("GET", "/chat/settings", support::settings(&["300", "301"]));
    let runtime = kit.start();
    let mut status = runtime.status();

    until(&mut status, "the blocked list", |now| {
        now.blocked.len() == 2
    })
    .await;
    runtime.set_blocked("302", true);
    runtime.set_blocked("300", false);
    let now = until(&mut status, "local changes", |now| {
        now.blocked.contains("302")
    })
    .await;
    let listed: Vec<String> = now
        .settings
        .as_ref()
        .unwrap()
        .blocked
        .iter()
        .map(|user| user.id.clone())
        .collect();
    assert_eq!(listed, ["301", "302"]);
    assert_eq!(
        now.blocked.into_iter().collect::<Vec<_>>(),
        ["301".to_owned(), "302".to_owned()]
    );
    assert_eq!(kit.calls("GET", "/chat/settings"), 1);
}

#[tokio::test]
async fn another_account_on_this_device_starts_with_an_empty_store() {
    let kit = Kit::signed_in();
    kit.script_ready_as(ME);
    let first = kit.start();
    let mut status = first.status();
    phase(&mut status, ChatPhase::Ready).await;
    let core = first.ready().unwrap();
    let device_id = core.device_id;
    let chat = uuid::Uuid::new_v4();
    core.store
        .put_conversations(&[sc_chat::testkit::fixtures::summary(chat, 3)])
        .unwrap();
    drop(core);
    drop(first);

    kit.script_ready_as(PEER);
    kit.script_ready_as(PEER);
    let second = kit.start();
    let mut status = second.status();
    let ready = phase(&mut status, ChatPhase::Ready).await;

    assert_eq!(ready.chat.user_id.as_deref(), Some(PEER));
    let core = second.ready().unwrap();
    assert_eq!(core.device_id, device_id);
    assert_eq!(core.store.me().unwrap().as_deref(), Some(PEER));
    assert_eq!(core.store.conversation(chat).unwrap(), None);
}
