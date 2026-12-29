use serde::Serialize;

use crate::curve::{CURVE_HEIGHT, CURVE_WIDTH, GAIN_STEP};
use crate::fx::{
    BASS_DB_RANGE, EFFECT_PRESETS, EIGHT_D_HZ_RANGE, EffectPreset, Fx, REVERB_PRESETS,
    REVERB_RANGE, ROOM_RANGE, Range, ReverbPreset, WARMTH_RANGE,
};
use crate::presets::{
    EQ_CUSTOM_PRESET_LIMIT, EQ_FREQUENCIES, EQ_MAX_GAIN, EQ_MIN_GAIN, EQ_PREAMP_MAX, EQ_PREAMP_MIN,
    EQ_PRESET_NAME_MAX,
};

pub const CATALOG_KEY: &str = "sound.catalog";

const PREAMP_STEP: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct SoundCatalog {
    pub effects: Vec<EffectScene>,
    pub reverb_presets: Vec<ReverbPreset>,
    pub fx_ranges: FxRanges,
    pub eq: EqBounds,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EffectScene {
    pub preset: EffectPreset,
    pub rate: f64,
    pub reverb: f64,
    pub room: f64,
    pub warmth: f64,
    pub eight_d: bool,
    pub eight_d_hz: f64,
    pub bass_db: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct FxRanges {
    pub reverb: Range,
    pub room: Range,
    pub warmth: Range,
    pub eight_d_hz: Range,
    pub bass_db: Range,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EqBand {
    pub hz: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EqBounds {
    pub bands: Vec<EqBand>,
    pub gain: Range,
    pub preamp: Range,
    pub name_max: usize,
    pub custom_limit: usize,
    pub curve_width: f64,
    pub curve_height: f64,
}

pub fn catalog() -> SoundCatalog {
    SoundCatalog {
        effects: EFFECT_PRESETS.into_iter().map(scene).collect(),
        reverb_presets: REVERB_PRESETS.to_vec(),
        fx_ranges: FxRanges {
            reverb: REVERB_RANGE,
            room: ROOM_RANGE,
            warmth: WARMTH_RANGE,
            eight_d_hz: EIGHT_D_HZ_RANGE,
            bass_db: BASS_DB_RANGE,
        },
        eq: EqBounds {
            bands: EQ_FREQUENCIES
                .into_iter()
                .map(|hz| EqBand {
                    hz,
                    label: label(hz),
                })
                .collect(),
            gain: Range {
                min: EQ_MIN_GAIN,
                max: EQ_MAX_GAIN,
                step: GAIN_STEP,
            },
            preamp: Range {
                min: EQ_PREAMP_MIN,
                max: EQ_PREAMP_MAX,
                step: PREAMP_STEP,
            },
            name_max: EQ_PRESET_NAME_MAX,
            custom_limit: EQ_CUSTOM_PRESET_LIMIT,
            curve_width: CURVE_WIDTH,
            curve_height: CURVE_HEIGHT,
        },
    }
}

fn scene(preset: EffectPreset) -> EffectScene {
    let fx = Fx::default().patched(preset.look());
    EffectScene {
        preset,
        rate: preset.resting_rate(),
        reverb: fx.reverb,
        room: fx.room,
        warmth: fx.warmth,
        eight_d: fx.eight_d,
        eight_d_hz: fx.eight_d_hz,
        bass_db: fx.bass_db,
    }
}

fn label(hz: u32) -> String {
    if hz >= 1000 {
        format!("{}K", hz / 1000)
    } else {
        hz.to_string()
    }
}
