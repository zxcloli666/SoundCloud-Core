use sc_dsp::FxSettings;
use serde::{Deserialize, Serialize};

use crate::speed::{PitchMode, Speed};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    pub fn clamp(self, value: f64) -> f64 {
        value.clamp(self.min, self.max)
    }
}

pub const DEFAULT_WARMTH: f64 = 0.55;

fn default_warmth() -> f64 {
    DEFAULT_WARMTH
}

pub const REVERB_RANGE: Range = Range {
    min: 0.0,
    max: 1.0,
    step: 0.01,
};
pub const ROOM_RANGE: Range = Range {
    min: 0.0,
    max: 1.0,
    step: 0.01,
};
pub const WARMTH_RANGE: Range = Range {
    min: 0.0,
    max: 1.0,
    step: 0.01,
};
pub const EIGHT_D_HZ_RANGE: Range = Range {
    min: 0.05,
    max: 0.5,
    step: 0.01,
};
pub const BASS_DB_RANGE: Range = Range {
    min: 0.0,
    max: 12.0,
    step: 0.5,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ReverbSpace {
    Room,
    Hall,
    Air,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct ReverbPreset {
    pub id: ReverbSpace,
    pub reverb: f64,
    pub room: f64,
    pub warmth: f64,
}

pub const REVERB_PRESETS: [ReverbPreset; 3] = [
    ReverbPreset {
        id: ReverbSpace::Room,
        reverb: 0.18,
        room: 0.11,
        warmth: 0.45,
    },
    ReverbPreset {
        id: ReverbSpace::Hall,
        reverb: 0.28,
        room: 0.43,
        warmth: 0.55,
    },
    ReverbPreset {
        id: ReverbSpace::Air,
        reverb: 0.42,
        room: 0.86,
        warmth: 0.68,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum EffectPreset {
    #[default]
    Off,
    #[serde(alias = "slowedReverb")]
    SlowedReverb,
    #[serde(alias = "spedUp")]
    SpedUp,
    #[serde(alias = "eightD")]
    EightD,
    Bass,
    Custom,
}

pub const EFFECT_PRESETS: [EffectPreset; 6] = [
    EffectPreset::Off,
    EffectPreset::SlowedReverb,
    EffectPreset::SpedUp,
    EffectPreset::EightD,
    EffectPreset::Bass,
    EffectPreset::Custom,
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ts-types", ts(optional_fields))]
pub struct FxPatch {
    pub reverb: Option<f64>,
    pub room: Option<f64>,
    pub warmth: Option<f64>,
    #[serde(alias = "eightD")]
    pub eight_d: Option<bool>,
    #[serde(alias = "eightDHz")]
    pub eight_d_hz: Option<f64>,
    #[serde(alias = "bassDb")]
    pub bass_db: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Fx {
    pub enabled: bool,
    pub preset: EffectPreset,
    pub restore: Option<Speed>,
    pub reverb: f64,
    pub room: f64,
    #[serde(default = "default_warmth")]
    pub warmth: f64,
    #[serde(alias = "eightD")]
    pub eight_d: bool,
    #[serde(alias = "eightDHz")]
    pub eight_d_hz: f64,
    #[serde(alias = "bassDb")]
    pub bass_db: f64,
}

impl Default for Fx {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: EffectPreset::Off,
            restore: None,
            reverb: 0.0,
            room: 0.5,
            warmth: DEFAULT_WARMTH,
            eight_d: false,
            eight_d_hz: 0.15,
            bass_db: 0.0,
        }
    }
}

impl EffectPreset {
    pub fn rate(self) -> Option<f64> {
        match self {
            Self::SlowedReverb => Some(0.85),
            Self::SpedUp => Some(1.25),
            _ => None,
        }
    }

    pub fn resting_rate(self) -> f64 {
        self.rate().unwrap_or(1.0)
    }

    pub fn look(self) -> FxPatch {
        let plain = FxPatch {
            reverb: Some(0.0),
            eight_d: Some(false),
            bass_db: Some(0.0),
            ..FxPatch::default()
        };
        match self {
            Self::SlowedReverb => FxPatch {
                reverb: Some(0.45),
                room: Some(0.75),
                warmth: Some(0.65),
                ..plain
            },
            Self::SpedUp => plain,
            Self::EightD => FxPatch {
                eight_d: Some(true),
                eight_d_hz: Some(0.15),
                ..plain
            },
            Self::Bass => FxPatch {
                bass_db: Some(8.0),
                ..plain
            },
            Self::Off | Self::Custom => FxPatch::default(),
        }
    }

    pub fn needs_premium(self) -> bool {
        self != Self::Off
    }
}

impl Fx {
    pub fn select(self, preset: EffectPreset, live: Speed) -> (Fx, Option<Speed>) {
        let restore = self.restore.unwrap_or(live);
        match preset {
            EffectPreset::Off => {
                let fx = Fx {
                    enabled: false,
                    preset,
                    restore: None,
                    ..self
                };
                (fx, self.restore)
            }
            EffectPreset::Custom => {
                let fx = Fx {
                    enabled: true,
                    preset,
                    restore: Some(restore),
                    ..self
                };
                (fx, None)
            }
            _ => {
                let speed = match preset.rate() {
                    Some(rate) => Speed {
                        rate,
                        pitch_mode: PitchMode::Auto,
                        ..live
                    },
                    None => restore,
                };
                let fx = Fx {
                    enabled: true,
                    preset,
                    restore: Some(restore),
                    ..self.patched(preset.look())
                };
                (fx, Some(speed))
            }
        }
    }

    pub fn toggled(self, live: Speed) -> (Fx, Option<Speed>) {
        if self.enabled {
            let fx = Fx {
                enabled: false,
                restore: None,
                ..self
            };
            return (fx, self.restore);
        }
        let preset = match self.preset {
            EffectPreset::Off => EffectPreset::SlowedReverb,
            preset => preset,
        };
        self.select(preset, live)
    }

    pub fn manual(self, patch: FxPatch, live: Speed) -> Fx {
        Fx {
            enabled: true,
            preset: EffectPreset::Custom,
            restore: Some(self.restore.unwrap_or(live)),
            ..self.patched(patch)
        }
    }

    pub fn patched(self, patch: FxPatch) -> Fx {
        Fx {
            reverb: within(patch.reverb, self.reverb, REVERB_RANGE),
            room: within(patch.room, self.room, ROOM_RANGE),
            warmth: within(patch.warmth, self.warmth, WARMTH_RANGE),
            eight_d: patch.eight_d.unwrap_or(self.eight_d),
            eight_d_hz: within(patch.eight_d_hz, self.eight_d_hz, EIGHT_D_HZ_RANGE),
            bass_db: within(patch.bass_db, self.bass_db, BASS_DB_RANGE),
            ..self
        }
    }

    pub fn engine(self) -> FxSettings {
        let on = self.enabled;
        FxSettings {
            reverb: if on { self.reverb as f32 } else { 0.0 },
            room: self.room as f32,
            warmth: self.warmth as f32,
            eight_d: on && self.eight_d,
            eight_d_hz: self.eight_d_hz as f32,
            bass_db: if on { self.bass_db as f32 } else { 0.0 },
        }
    }
}

fn within(value: Option<f64>, fallback: f64, range: Range) -> f64 {
    range.clamp(value.filter(|value| value.is_finite()).unwrap_or(fallback))
}
