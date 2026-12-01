use crate::types::{VideoSync, VideoSyncPhase};

pub const DRIFT_HOLD_SEC: f64 = 0.15;
pub const DRIFT_SETTLED_SEC: f64 = 0.04;
pub const DRIFT_JUMP_SEC: f64 = 0.5;
pub const NUDGE: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Waiting,
    Active(f64),
    Ended(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SyncDecision {
    Wait,
    End(f64),
    Hold { rate: f64 },
    Nudge { rate: f64 },
    Jump { position_s: f64, rate: f64 },
}

pub fn video_target(audio_s: f64, offset_ms: i64, looped: bool, duration_s: Option<f64>) -> Target {
    let raw = audio_s + (offset_ms as f64) / 1000.0;
    if looped {
        let pos = match valid_duration(duration_s) {
            Some(dur) => raw.rem_euclid(dur),
            None => raw.max(0.0),
        };
        return Target::Active(pos);
    }
    if raw < 0.0 {
        return Target::Waiting;
    }
    if let Some(dur) = valid_duration(duration_s)
        && raw >= dur
    {
        return Target::Ended(dur);
    }
    Target::Active(raw)
}

pub fn signed_drift(current_s: f64, target_s: f64, looped: bool, duration_s: Option<f64>) -> f64 {
    if looped && let Some(dur) = valid_duration(duration_s) {
        let raw = (current_s - target_s).rem_euclid(dur);
        return if raw > dur * 0.5 { raw - dur } else { raw };
    }
    current_s - target_s
}

pub fn sync_step(
    audio_s: f64,
    current_s: f64,
    offset_ms: i64,
    looped: bool,
    duration_s: Option<f64>,
    base_rate: f64,
    nudging: bool,
) -> SyncDecision {
    let rate = safe_rate(base_rate);
    match video_target(audio_s, offset_ms, looped, duration_s) {
        Target::Waiting => SyncDecision::Wait,
        Target::Ended(dur) => SyncDecision::End(dur),
        Target::Active(target_s) => {
            let drift = signed_drift(current_s, target_s, looped, duration_s);
            let hold = if nudging {
                DRIFT_SETTLED_SEC
            } else {
                DRIFT_HOLD_SEC
            };
            if drift.abs() <= hold {
                SyncDecision::Hold { rate }
            } else if drift.abs() <= DRIFT_JUMP_SEC {
                let factor = if drift > 0.0 {
                    1.0 - NUDGE
                } else {
                    1.0 + NUDGE
                };
                SyncDecision::Nudge {
                    rate: rate * factor,
                }
            } else {
                SyncDecision::Jump {
                    position_s: target_s,
                    rate,
                }
            }
        }
    }
}

pub fn next_boundary_secs(
    audio_s: f64,
    offset_ms: i64,
    looped: bool,
    duration_s: Option<f64>,
) -> Option<f64> {
    if looped {
        return None;
    }
    let raw = audio_s + (offset_ms as f64) / 1000.0;
    if raw < 0.0 {
        return Some(-raw);
    }
    let dur = valid_duration(duration_s)?;
    (raw < dur).then_some(dur - raw)
}

pub fn extrapolate(anchor: &VideoSync, now_ms: u64, looped: bool, duration_s: Option<f64>) -> f64 {
    let pos = if anchor.playing {
        anchor.position_s + now_ms.saturating_sub(anchor.at_ms) as f64 / 1000.0 * anchor.rate
    } else {
        anchor.position_s
    };
    if looped && let Some(dur) = valid_duration(duration_s) {
        return pos.rem_euclid(dur);
    }
    pos
}

pub fn phase_of(target: Target) -> (VideoSyncPhase, f64) {
    match target {
        Target::Waiting => (VideoSyncPhase::Waiting, 0.0),
        Target::Active(pos) => (VideoSyncPhase::Active, pos),
        Target::Ended(dur) => (VideoSyncPhase::Ended, dur),
    }
}

pub fn valid_duration(duration_s: Option<f64>) -> Option<f64> {
    duration_s.filter(|dur| dur.is_finite() && *dur > 0.0)
}

pub fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_offset_waits_and_ends() {
        assert_eq!(video_target(1.0, -3000, false, Some(20.0)), Target::Waiting);
        assert_eq!(
            video_target(5.0, -3000, false, Some(20.0)),
            Target::Active(2.0)
        );
        assert_eq!(
            video_target(25.0, -3000, false, Some(20.0)),
            Target::Ended(20.0)
        );
    }

    #[test]
    fn loop_wraps_target_and_circular_drift() {
        assert_eq!(video_target(23.5, 0, true, Some(10.0)), Target::Active(3.5));
        assert_eq!(
            video_target(1.0, -2000, true, Some(10.0)),
            Target::Active(9.0)
        );
        let seam_behind = signed_drift(9.95, 0.05, true, Some(10.0));
        assert!((seam_behind + 0.10).abs() < 1e-9);
        let seam_ahead = signed_drift(0.05, 9.95, true, Some(10.0));
        assert!((seam_ahead - 0.10).abs() < 1e-9);

        assert_eq!(
            sync_step(10.05, 9.95, 0, true, Some(10.0), 1.0, false),
            SyncDecision::Hold { rate: 1.0 }
        );
        assert_eq!(
            sync_step(10.05, 9.70, 0, true, Some(10.0), 1.0, false),
            SyncDecision::Nudge { rate: 1.05 }
        );
        assert_eq!(
            sync_step(10.0, 5.0, 0, true, Some(10.0), 1.0, false),
            SyncDecision::Jump {
                position_s: 0.0,
                rate: 1.0,
            }
        );
    }

    #[test]
    fn drift_hysteresis_holds_nudges_and_jumps() {
        assert_eq!(
            sync_step(10.0, 10.10, 0, false, Some(60.0), 1.0, false),
            SyncDecision::Hold { rate: 1.0 }
        );
        assert_eq!(
            sync_step(10.0, 10.10, 0, false, Some(60.0), 1.0, true),
            SyncDecision::Nudge { rate: 0.95 }
        );
        assert_eq!(
            sync_step(10.0, 10.03, 0, false, Some(60.0), 1.0, true),
            SyncDecision::Hold { rate: 1.0 }
        );
        assert_eq!(
            sync_step(10.0, 9.70, 0, false, Some(60.0), 1.0, false),
            SyncDecision::Nudge { rate: 1.05 }
        );
        assert_eq!(
            sync_step(10.0, 11.0, 0, false, Some(60.0), 1.0, false),
            SyncDecision::Jump {
                position_s: 10.0,
                rate: 1.0,
            }
        );
    }
}
