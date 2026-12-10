use sc_rooms::clock::{ClockCalibrator, SAMPLE_LIMIT, position_at};
use sc_rooms::drift::{
    DRIFT_DEADBAND_SEC, DRIFT_SEEK_SEC, DRIFT_SETTLED_SEC, DriftAction, NUDGE_STEP, evaluate_drift,
};
use sc_rooms::wire::WirePlayback;
use sc_rooms::{RoomPlaybackStatus, RoomSyncStatus};

#[test]
fn clock_calibrator_picks_lowest_rtt_over_bounded_window() {
    let mut cal = ClockCalibrator::default();
    cal.record(1_000, 1_400, 3_200);
    cal.record(2_000, 2_040, 4_020);
    assert_eq!(cal.best_offset().round() as i64, 2_000);
    assert_eq!(cal.one_way_delay().round() as i64, 20);

    for i in 0..(SAMPLE_LIMIT as i64 + 2) {
        let base = 10_000 + i * 1_000;
        cal.record(base, base + 100, base + 5_050);
    }
    assert_eq!(cal.best_offset().round() as i64, 5_000);
    assert_eq!(cal.one_way_delay().round() as i64, 50);

    let playing = WirePlayback {
        status: RoomPlaybackStatus::Playing,
        position_ms: 10_000,
        at: 5_000,
        rate: 1.5,
        ..WirePlayback::default()
    };
    assert_eq!(position_at(&playing, 7_000.0).round() as i64, 13_000);

    let paused = WirePlayback {
        status: RoomPlaybackStatus::Paused,
        position_ms: 10_000,
        at: 5_000,
        rate: 1.5,
        ..WirePlayback::default()
    };
    assert_eq!(position_at(&paused, 9_000.0).round() as i64, 10_000);
}

#[test]
fn drift_deadband_hysteresis_gentle_nudge_and_seek() {
    let inside = evaluate_drift(
        5.0 + DRIFT_DEADBAND_SEC - 0.05,
        5.0,
        Some(60.0),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(inside.action, DriftAction::Hold);
    assert_eq!(inside.sync, RoomSyncStatus::Synced);
    assert!(!inside.nudging);

    let nudged = evaluate_drift(
        5.0 + DRIFT_DEADBAND_SEC + 0.10,
        5.0,
        Some(60.0),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(
        nudged.action,
        DriftAction::Nudge {
            factor: 1.0 + NUDGE_STEP
        }
    );
    assert_eq!(nudged.sync, RoomSyncStatus::CatchingUp);
    assert!(nudged.nudging);

    let hyst = evaluate_drift(
        5.0 + DRIFT_SETTLED_SEC + 0.05,
        5.0,
        Some(60.0),
        true,
        false,
        true,
    )
    .unwrap();
    assert_eq!(
        hyst.action,
        DriftAction::Nudge {
            factor: 1.0 + NUDGE_STEP
        }
    );
    assert!(hyst.nudging);

    let settled = evaluate_drift(
        5.0 + DRIFT_SETTLED_SEC - 0.05,
        5.0,
        Some(60.0),
        true,
        false,
        true,
    )
    .unwrap();
    assert_eq!(settled.action, DriftAction::Hold);
    assert!(!settled.nudging);

    let seek = evaluate_drift(
        5.0 + DRIFT_SEEK_SEC + 0.2,
        5.0,
        Some(60.0),
        false,
        false,
        true,
    )
    .unwrap();
    assert!(matches!(seek.action, DriftAction::Seek { .. }));

    let cooled = evaluate_drift(
        5.0 + DRIFT_SEEK_SEC + 0.2,
        5.0,
        Some(60.0),
        false,
        false,
        false,
    )
    .unwrap();
    assert!(matches!(cooled.action, DriftAction::Nudge { .. }));

    let forced = evaluate_drift(5.45, 5.0, Some(60.0), false, true, false).unwrap();
    assert!(matches!(forced.action, DriftAction::Seek { .. }));

    assert!(evaluate_drift(65.0, 5.0, Some(60.0), false, false, true).is_none());
}
