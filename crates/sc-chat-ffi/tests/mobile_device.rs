mod fake;
mod support;

use fake::{TOKEN, World};
use sc_chat::testkit::{DEVICE, Step};
use sc_chat::{ChatError, ChatPhase};
use serde_json::json;

#[tokio::test]
async fn a_full_device_list_waits_and_signs_in_once_a_slot_frees() {
    let world = World::new(Vec::new());
    world.script_config();
    world
        .server
        .on("POST", "/chat/devices", Step::Fail(ChatError::DeviceCap));
    let phone = world.phone();

    phone.sign_in(TOKEN).await;
    world.clock.napping("the floor", |ms| ms == 2_000).await;

    assert_eq!(world.calls("POST", "/chat/devices"), 1);
    let waiting = phone.client.status();
    assert_eq!(waiting.phase, ChatPhase::Starting);
    assert_eq!(waiting.device_id, None);

    world.script_ready();
    world.clock.pass("the floor", |ms| ms == 2_000).await;
    world
        .clock
        .pass("the recheck", |ms| (238_000..=358_000).contains(&ms))
        .await;

    let ready = phone.phases.phase(ChatPhase::Ready).await;
    assert_eq!(ready.device_id, Some(DEVICE));
    assert_eq!(world.calls("POST", "/chat/devices"), 2);
}

#[tokio::test]
async fn every_start_refreshes_the_device_with_its_current_caps() {
    let world = World::new(Vec::new());
    world.script_ready();
    let phone = world.phone_as("1.0.0");
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Ready).await;
    let first = world.server.calls_to("PUT", "/chat/devices/me");
    assert_eq!(
        first[0].body,
        json!({"app_version": "1.0.0", "caps": ["public_chat"]})
    );
    drop(phone);

    world.script_ready();
    let phone = world.phone_as("2.0.0");
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Ready).await;

    let refreshed = world.server.calls_to("PUT", "/chat/devices/me");
    assert_eq!(refreshed.len(), 2);
    assert_eq!(
        refreshed[1].body,
        json!({"app_version": "2.0.0", "caps": ["public_chat"]})
    );
}
