mod fake;
mod support;

use fake::{TOKEN, World};
use sc_chat::ChatPhase;

const MARKER: &str = "signed-out";

#[tokio::test]
async fn a_chat_log_out_survives_a_restart_on_the_same_dir() {
    let world = World::new(Vec::new());
    world.script_ready();
    let phone = world.phone();
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Ready).await;

    phone.client.log_out().await.unwrap();
    phone.phases.phase(ChatPhase::Unbound).await;
    assert!(world.dir.join(MARKER).exists());
    assert_eq!(world.calls("DELETE", "/chat/devices/me"), 1);
    assert!(world.keys.names().is_empty());
    drop(phone);

    let calls = world.server.calls().len();
    let asks = world.keys.calls();
    let phone = world.phone();
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Unbound).await;
    assert_eq!(world.server.calls().len(), calls);
    assert_eq!(world.keys.calls(), asks);

    world.script_ready();
    phone.client.set_session(Some("new-session".into()));
    phone.phases.phase(ChatPhase::Ready).await;
    assert!(!world.dir.join(MARKER).exists());
}

#[tokio::test]
async fn a_relogin_with_the_same_session_after_a_log_out_binds_a_new_device() {
    let world = World::new(Vec::new());
    world.script_ready();
    let phone = world.phone();
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Ready).await;
    phone.client.log_out().await.unwrap();
    phone.phases.phase(ChatPhase::Unbound).await;

    world.script_ready();
    phone.client.set_session(Some(TOKEN.into()));

    phone.phases.phase(ChatPhase::Ready).await;
    assert!(!world.dir.join(MARKER).exists());
}
