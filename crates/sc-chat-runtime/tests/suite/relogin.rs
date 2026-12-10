use crate::support;

use sc_chat::testkit::{DEVICE, ME, Step};
use sc_chat::{ChatError, ChatPhase};
use support::{Kit, TOKEN, phase, until};

const MARKER: &str = "signed-out";

fn bound_other(kit: &Kit) {
    kit.server.on(
        "GET",
        "/chat/config",
        Step::Fail(ChatError::SessionBoundOther),
    );
    kit.server
        .json("DELETE", "/chat/devices/me", serde_json::json!({}));
}

#[tokio::test]
async fn a_session_bound_to_another_account_drops_this_device_once() {
    let kit = Kit::signed_in();
    bound_other(&kit);
    let runtime = kit.start();
    let mut status = runtime.status();

    phase(&mut status, ChatPhase::BoundOther).await;
    kit.vault
        .until("the keys are wiped", |vault| vault.names().is_empty())
        .await;

    assert!(kit.dir.join(MARKER).exists());
    assert!(runtime.status().borrow().chat.device_id.is_none());
    assert!(runtime.ready().is_err());
    assert_eq!(kit.calls("DELETE", "/chat/devices/me"), 1);
    assert_eq!(kit.calls("POST", "/chat/devices"), 0);
}

#[tokio::test]
async fn a_relogin_after_the_drop_registers_a_new_device() {
    let kit = Kit::signed_in();
    bound_other(&kit);
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::BoundOther).await;
    until(&mut status, "the device is dropped", |_| {
        kit.calls("DELETE", "/chat/devices/me") == 1
    })
    .await;

    kit.script_ready();
    kit.sign_in("relogged");

    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(ready.chat.device_id, Some(DEVICE));
    assert_eq!(ready.chat.user_id.as_deref(), Some(ME));
    assert!(!kit.dir.join(MARKER).exists());
    assert_eq!(kit.calls("POST", "/chat/devices"), 1);
}

#[tokio::test]
async fn the_same_session_announced_again_restarts_a_stuck_chat() {
    let kit = Kit::signed_in();
    bound_other(&kit);
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::BoundOther).await;
    until(&mut status, "the device is dropped", |_| {
        kit.calls("DELETE", "/chat/devices/me") == 1
    })
    .await;

    kit.script_ready();
    kit.sign_in(TOKEN);

    phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(kit.calls("DELETE", "/chat/devices/me"), 1);
}
