use crate::types::PitchMode;
pub use sc_sound::{
    PITCH_MAX, PITCH_MIN, RATE_DEFAULT, RATE_MAX, RATE_MIN, clamp_pitch, clamp_rate,
};

pub const VOLUME_START: u32 = 70;
pub const VOLUME_DEFAULT: u32 = 100;
pub const VOLUME_MAX: u32 = 200;

const RESTART_AFTER_SEC: f64 = 3.0;

pub fn clamp_volume(volume: f64) -> Option<u32> {
    volume
        .is_finite()
        .then(|| round(volume.clamp(0.0, VOLUME_MAX as f64)) as u32)
}

pub fn effective_pitch(rate: f64, mode: PitchMode, manual: f64) -> f64 {
    match mode {
        PitchMode::Auto => clamp_pitch(rate.max(0.01).log2() * 12.0),
        PitchMode::Manual => clamp_pitch(manual),
    }
}

pub fn ear_volume(linear: f64) -> f64 {
    if linear < 100.0 {
        round(10.0 * linear.max(0.0).sqrt())
    } else {
        linear
    }
}

pub fn restarts_on_prev(position: f64, audible_from: f64) -> bool {
    position - audible_from > RESTART_AFTER_SEC
}

fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}
