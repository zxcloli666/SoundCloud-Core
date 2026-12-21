use sc_chat::{ChatError, ChatPhase};

use super::{DeviceLimit, limit_wait, next_limit, opens_by};
use crate::halt::Halt;

const DAY: i64 = 24 * 3_600_000;

#[test]
fn too_many_new_devices_wait_visibly_and_recheck_every_few_minutes() {
    for _ in 0..20 {
        assert!(matches!(
            limit_wait(),
            Halt::Wait(ChatPhase::Starting, pause) if (240_000..=360_000).contains(&pause)
        ));
    }
}

#[test]
fn the_sign_in_limit_opens_within_a_day_of_the_first_refusal() {
    let daily = |opens_by| Some(DeviceLimit::Daily { opens_by });
    assert_eq!(opens_by(None, 1_000), 1_000 + DAY);
    assert_eq!(opens_by(daily(1_000 + DAY), 5_000), 1_000 + DAY);
    assert_eq!(opens_by(daily(1_000 + DAY), 2_000 + DAY), 2_000 + 2 * DAY);
    assert_eq!(
        opens_by(Some(DeviceLimit::Cap { devices_max: 10 }), 5_000),
        5_000 + DAY
    );
}

#[test]
fn a_full_account_waits_for_a_removed_device_and_names_no_time() {
    let cap = next_limit(&ChatError::DeviceCap, None, 1_000, 7);
    assert_eq!(cap, Some(DeviceLimit::Cap { devices_max: 7 }));
    assert_eq!(
        serde_json::to_value(cap).unwrap(),
        serde_json::json!({"kind": "cap", "devices_max": 7})
    );
    let daily = next_limit(&ChatError::RequestLimit, cap, 2_000, 7);
    assert_eq!(
        daily,
        Some(DeviceLimit::Daily {
            opens_by: 2_000 + DAY
        })
    );
    assert_eq!(
        serde_json::to_value(daily).unwrap(),
        serde_json::json!({"kind": "daily", "opens_by": 2_000 + DAY})
    );
    assert_eq!(next_limit(&ChatError::Offline, daily, 3_000, 7), None);
    assert_eq!(next_limit(&ChatError::Protocol, None, 3_000, 7), None);
}
