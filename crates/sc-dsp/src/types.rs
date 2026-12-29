pub const EQ_BANDS: usize = 10;
pub const EQ_FREQS: [f64; EQ_BANDS] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_Q: f64 = 1.414;
pub const EQ_MAX_GAIN_DB: f64 = 12.0;
pub const EQ_PREAMP_MIN_DB: f64 = -24.0;
pub const EQ_PREAMP_MAX_DB: f64 = 6.0;
pub const DEFAULT_WARMTH: f32 = 0.55;

#[cfg(feature = "serde")]
fn default_warmth() -> f32 {
    DEFAULT_WARMTH
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub struct EqParams {
    pub enabled: bool,
    pub gains: [f64; EQ_BANDS],
    pub preamp: f64,
}

impl Default for EqParams {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.0; EQ_BANDS],
            preamp: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub struct FxSettings {
    pub reverb: f32,
    pub room: f32,
    #[cfg_attr(feature = "serde", serde(default = "default_warmth"))]
    pub warmth: f32,
    pub eight_d: bool,
    pub eight_d_hz: f32,
    pub bass_db: f32,
}

impl Default for FxSettings {
    fn default() -> Self {
        Self {
            reverb: 0.0,
            room: 0.5,
            warmth: DEFAULT_WARMTH,
            eight_d: false,
            eight_d_hz: 0.15,
            bass_db: 0.0,
        }
    }
}

impl FxSettings {
    pub fn is_idle(self) -> bool {
        self.reverb <= 0.0 && !self.eight_d && self.bass_db <= 0.0
    }
}

pub fn frames_for_ms(ms: f64, sample_rate: u32) -> usize {
    ((ms / 1000.0) * f64::from(sample_rate.max(1))) as usize
}
