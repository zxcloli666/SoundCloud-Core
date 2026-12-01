use crate::types::RoomSyncStatus;

pub const DRIFT_DEADBAND_SEC: f64 = 0.35;
pub const DRIFT_SETTLED_SEC: f64 = 0.15;
pub const DRIFT_BADGE_SEC: f64 = 0.35;
pub const DRIFT_SEEK_SEC: f64 = 1.00;
pub const NUDGE_STEP: f64 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DriftAction {
    Hold,
    Nudge { factor: f64 },
    Seek { target: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftDecision {
    pub action: DriftAction,
    pub sync: RoomSyncStatus,
    pub drift_ms: i64,
    pub nudging: bool,
}

pub fn evaluate_drift(
    expected_sec: f64,
    actual_sec: f64,
    duration_sec: Option<f64>,
    was_nudging: bool,
    force: bool,
    cooldown_ready: bool,
) -> Option<DriftDecision> {
    if !expected_sec.is_finite() || !actual_sec.is_finite() || expected_sec < 0.0 {
        return None;
    }
    if let Some(duration) = duration_sec
        && duration > 0.0
        && expected_sec > duration
    {
        return None;
    }
    let diff = expected_sec - actual_sec;
    let abs = diff.abs();
    let drift_ms = (diff * 1000.0).round() as i64;
    let badge = if abs > DRIFT_BADGE_SEC {
        RoomSyncStatus::CatchingUp
    } else {
        RoomSyncStatus::Synced
    };
    let must_seek = abs > DRIFT_SEEK_SEC || (force && abs > DRIFT_BADGE_SEC);
    if must_seek {
        if force || cooldown_ready {
            return Some(DriftDecision {
                action: DriftAction::Seek {
                    target: expected_sec,
                },
                sync: RoomSyncStatus::CatchingUp,
                drift_ms,
                nudging: false,
            });
        }
        let factor = if diff > 0.0 {
            1.0 + NUDGE_STEP
        } else {
            1.0 - NUDGE_STEP
        };
        return Some(DriftDecision {
            action: DriftAction::Nudge { factor },
            sync: RoomSyncStatus::CatchingUp,
            drift_ms,
            nudging: true,
        });
    }
    let threshold = if was_nudging {
        DRIFT_SETTLED_SEC
    } else {
        DRIFT_DEADBAND_SEC
    };
    if abs > threshold {
        let factor = if diff > 0.0 {
            1.0 + NUDGE_STEP
        } else {
            1.0 - NUDGE_STEP
        };
        return Some(DriftDecision {
            action: DriftAction::Nudge { factor },
            sync: badge,
            drift_ms,
            nudging: true,
        });
    }
    Some(DriftDecision {
        action: DriftAction::Hold,
        sync: RoomSyncStatus::Synced,
        drift_ms,
        nudging: false,
    })
}
