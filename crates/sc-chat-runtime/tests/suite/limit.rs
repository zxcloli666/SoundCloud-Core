use crate::support;

use sc_chat::testkit::{DEVICE, ME, START_MS, Step};
use sc_chat::{ChatError, ChatPhase};
use sc_chat_runtime::DeviceLimit;
use support::{Kit, config, phase, until};

const DAY_MS: i64 = 24 * 3_600_000;

async fn pass_the_recheck(kit: &Kit) {
    kit.clock.pass("the floor", |ms| ms == 2_000).await;
    kit.clock
        .pass("the recheck", |ms| (238_000..=358_000).contains(&ms))
        .await;
}

fn refuse(kit: &Kit, error: ChatError) {
    kit.server
        .json("GET", "/chat/config", config(true, Some(ME)));
    kit.server.on("POST", "/chat/devices", Step::Fail(error));
}

#[tokio::test]
async fn a_full_device_list_waits_and_signs_in_once_a_slot_frees() {
    let kit = Kit::signed_in();
    refuse(&kit, ChatError::DeviceCap);
    let runtime = kit.start();
    let mut status = runtime.status();

    let limited = until(&mut status, "the device cap", |now| {
        now.device_limit.is_some()
    })
    .await;
    assert_eq!(
        limited.device_limit,
        Some(DeviceLimit::Cap { devices_max: 10 })
    );
    assert_eq!(limited.chat.phase, ChatPhase::Starting);
    assert_eq!(limited.chat.device_id, None);

    kit.script_ready();
    pass_the_recheck(&kit).await;

    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(ready.device_limit, None);
    assert_eq!(ready.chat.device_id, Some(DEVICE));
    assert_eq!(kit.calls("POST", "/chat/devices"), 2);
}

#[tokio::test]
async fn the_daily_limit_keeps_its_first_opening_time_across_rechecks() {
    let kit = Kit::signed_in();
    refuse(&kit, ChatError::RequestLimit);
    refuse(&kit, ChatError::RequestLimit);
    let runtime = kit.start();
    let mut status = runtime.status();
    let daily = DeviceLimit::Daily {
        opens_by: START_MS + DAY_MS,
    };

    until(&mut status, "the daily limit", |now| {
        now.device_limit == Some(daily) && now.chat.phase == ChatPhase::Starting
    })
    .await;

    pass_the_recheck(&kit).await;
    kit.clock
        .napping("the second recheck", |ms| ms == 2_000)
        .await;
    assert_eq!(kit.calls("POST", "/chat/devices"), 2);
    assert_eq!(status.borrow().device_limit, Some(daily));

    kit.script_ready();
    pass_the_recheck(&kit).await;

    let ready = phase(&mut status, ChatPhase::Ready).await;
    assert_eq!(ready.device_limit, None);
}
