use crate::ab::{cycle, nudge};
use crate::sound::{
    clamp_pitch, clamp_rate, clamp_volume, ear_volume, effective_pitch, restarts_on_prev,
};
use crate::types::{AbBound, AbLoop, PitchMode};

fn gain(volume: f64) -> f64 {
    let level = volume.clamp(0.0, 200.0) / 100.0;
    if level < 1.0 { level * level } else { level }
}

#[test]
fn volume_is_rounded_into_range_and_nan_is_refused() {
    assert_eq!(clamp_volume(55.4), Some(55));
    assert_eq!(clamp_volume(55.5), Some(56));
    assert_eq!(clamp_volume(-3.0), Some(0));
    assert_eq!(clamp_volume(250.0), Some(200));
    assert_eq!(clamp_volume(f64::NAN), None);
    assert_eq!(clamp_volume(f64::INFINITY), None);
}

#[test]
fn rate_and_pitch_snap_to_their_steps() {
    assert_eq!(clamp_rate(1.234), 1.23);
    assert_eq!(clamp_rate(0.1), 0.5);
    assert_eq!(clamp_rate(3.0), 2.0);
    assert_eq!(clamp_rate(f64::NAN), 1.0);
    assert_eq!(clamp_pitch(2.3), 2.5);
    assert_eq!(clamp_pitch(-0.25), 0.0);
    assert_eq!(clamp_pitch(-0.3), -0.5);
    assert_eq!(clamp_pitch(-20.0), -12.0);
    assert_eq!(clamp_pitch(f64::NAN), 0.0);
}

#[test]
fn auto_pitch_follows_the_rate_and_manual_pitch_is_its_own() {
    assert_eq!(effective_pitch(2.0, PitchMode::Auto, 5.0), 12.0);
    assert_eq!(effective_pitch(0.5, PitchMode::Auto, 5.0), -12.0);
    assert_eq!(effective_pitch(1.0, PitchMode::Auto, 5.0), 0.0);
    assert_eq!(effective_pitch(1.06, PitchMode::Auto, 0.0), 1.0);
    assert_eq!(effective_pitch(2.0, PitchMode::Manual, 3.2), 3.0);
}

#[test]
fn an_old_volume_keeps_its_loudness() {
    for percent in 1..=200 {
        let percent = percent as f64;
        let drift = 20.0 * gain(ear_volume(percent)).log10() - 20.0 * (percent / 100.0).log10();
        assert!(drift.abs() < 0.4, "{percent}% drifts by {drift} dB");
    }
    assert_eq!(ear_volume(0.0), 0.0);
    assert_eq!(ear_volume(25.0), 50.0);
    assert_eq!(ear_volume(49.0), 70.0);
    assert_eq!(ear_volume(100.0), 100.0);
    assert_eq!(ear_volume(140.0), 140.0);
}

#[test]
fn a_track_in_its_first_seconds_gives_way_to_the_previous_one() {
    assert!(!restarts_on_prev(0.0, 0.0));
    assert!(!restarts_on_prev(3.0, 0.0));
    assert!(restarts_on_prev(3.1, 0.0));
}

#[test]
fn skipped_silence_does_not_count_as_played() {
    assert!(!restarts_on_prev(7.5, 7.5));
    assert!(!restarts_on_prev(9.0, 7.5));
    assert!(restarts_on_prev(11.0, 7.5));
}

#[test]
fn a_restart_on_its_way_over_the_silence_still_leads_back() {
    assert!(!restarts_on_prev(0.0, 7.5));
}

#[test]
fn ab_points_cycle_from_a_to_b_to_off() {
    let a = cycle(None, 10.0);
    assert_eq!(a, Some(AbLoop { a: 10.0, b: None }));
    let ab = cycle(a, 20.0);
    assert_eq!(
        ab,
        Some(AbLoop {
            a: 10.0,
            b: Some(20.0)
        })
    );
    assert_eq!(cycle(ab, 30.0), None);
    assert_eq!(
        cycle(a, 4.0),
        Some(AbLoop {
            a: 4.0,
            b: Some(10.0)
        })
    );
    assert_eq!(cycle(a, 10.1), None);
    assert_eq!(cycle(None, -5.0), Some(AbLoop { a: 0.0, b: None }));
    assert_eq!(cycle(a, f64::NAN), a);
}

#[test]
fn ab_bounds_keep_their_gap() {
    let ab = Some(AbLoop {
        a: 10.0,
        b: Some(20.0),
    });
    assert_eq!(
        nudge(ab, AbBound::A, 12.0),
        Some(AbLoop {
            a: 12.0,
            b: Some(20.0)
        })
    );
    assert_eq!(nudge(ab, AbBound::A, 19.9), ab);
    assert_eq!(
        nudge(ab, AbBound::B, 15.0),
        Some(AbLoop {
            a: 10.0,
            b: Some(15.0)
        })
    );
    assert_eq!(nudge(ab, AbBound::B, 10.1), ab);
    assert_eq!(nudge(None, AbBound::A, 3.0), None);
    assert_eq!(nudge(ab, AbBound::B, f64::NAN), ab);
    let pending = Some(AbLoop { a: 10.0, b: None });
    assert_eq!(
        nudge(pending, AbBound::A, 50.0),
        Some(AbLoop { a: 50.0, b: None })
    );
}
