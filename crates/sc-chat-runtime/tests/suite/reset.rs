use crate::support;

use sc_chat::{ChatPhase, KeyStorage};
use sc_chat_runtime::{ResetPlan, choose_plan};
use support::{Kit, phase};

#[tokio::test]
async fn a_key_reset_with_chats_open_resets_in_place_and_unbinds() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let removed = kit.held.hold("DELETE", "/chat/devices/me");
    let runtime = kit.start();
    let mut status = runtime.status();
    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(ready.reset_plan, ResetPlan::InPlace);

    runtime.reset_keys().await.unwrap();

    let unbound = phase(&mut status, ChatPhase::Unbound).await;
    assert_eq!(kit.vault.resets(), vec![ResetPlan::InPlace]);
    assert!(
        kit.database_files().is_empty(),
        "{:?}",
        kit.database_files()
    );
    assert!(kit.dir.join("signed-out").exists());
    assert_eq!(
        unbound.reset_plan,
        choose_plan(false, cfg!(windows), KeyStorage::Os, false)
    );
    removed.reached().await;
    removed.open();
}
