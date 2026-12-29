use serde::{Deserialize, Serialize};

pub const RATE_MIN: f64 = 0.5;
pub const RATE_MAX: f64 = 2.0;
pub const RATE_DEFAULT: f64 = 1.0;

pub const PITCH_MIN: f64 = -12.0;
pub const PITCH_MAX: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PitchMode {
    #[default]
    Auto,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Speed {
    pub rate: f64,
    pub pitch: f64,
    #[serde(alias = "pitchMode")]
    pub pitch_mode: PitchMode,
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            rate: RATE_DEFAULT,
            pitch: 0.0,
            pitch_mode: PitchMode::Auto,
        }
    }
}

impl Speed {
    pub fn clamped(self) -> Self {
        Self {
            rate: clamp_rate(self.rate),
            pitch: clamp_pitch(self.pitch),
            ..self
        }
    }
}

pub fn clamp_rate(rate: f64) -> f64 {
    if !rate.is_finite() {
        return RATE_DEFAULT;
    }
    round(rate.clamp(RATE_MIN, RATE_MAX) * 100.0) / 100.0
}

pub fn clamp_pitch(semitones: f64) -> f64 {
    if !semitones.is_finite() {
        return 0.0;
    }
    round(semitones.clamp(PITCH_MIN, PITCH_MAX) * 2.0) / 2.0
}

fn round(value: f64) -> f64 {
    let r = (value + 0.5).floor();
    if r == 0.0 { 0.0 } else { r }
}
