use sc_i18n::{Lang, text};
use sc_settings::{EQ_BAND_COUNT, EQ_CUSTOM_PRESET_LIMIT, EQ_PRESETS, Settings};
use serde::Serialize;
use ts_rs::TS;

use crate::curve::{CURVE_HEIGHT, CURVE_WIDTH, Point, band_x, curve_path, curve_points, gain_y};
use crate::eq::Equalizer;
use crate::fx::{EffectPreset, Fx};
use crate::tokens::{SoundSnapshot, SoundToken, shapes_sound, sound_tokens, speaks_for_itself};

pub const EQ_KEY: &str = "sound.eq";
pub const EFFECTS_KEY: &str = "sound.effects";
pub const PRESETS_KEY: &str = "sound.presets";
pub const TRACK_KEY: &str = "sound.track";
pub const TOKENS_KEY: &str = "sound.tokens";

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SoundEq {
    pub enabled: bool,
    pub gains: [f64; EQ_BAND_COUNT],
    pub preset: String,
    pub preamp: Option<f64>,
    pub auto_preamp: f64,
    pub clipping: bool,
    pub changed: bool,
    pub curve: String,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SoundEffects {
    pub enabled: bool,
    pub preset: EffectPreset,
    pub active: EffectPreset,
    pub locked: bool,
    pub reverb: f64,
    pub room: f64,
    pub warmth: f64,
    pub eight_d: bool,
    pub eight_d_hz: f64,
    pub bass_db: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct EqPresetItem {
    pub id: String,
    pub name: String,
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SoundPresets {
    pub items: Vec<EqPresetItem>,
    pub full: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SoundTrack {
    pub saved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct SoundTokens {
    pub tokens: Vec<SoundToken>,
    pub speaks: bool,
    pub changed: bool,
}

impl SoundEq {
    pub(crate) fn of(eq: &Equalizer) -> Self {
        let auto_preamp = sc_audio::eq::auto_preamp(&eq.gains);
        let curve = curve_path(&curve_points(&eq.gains, CURVE_WIDTH, CURVE_HEIGHT));
        Self {
            enabled: eq.enabled,
            gains: eq.gains,
            preset: eq.preset.clone(),
            preamp: eq.preamp,
            auto_preamp,
            clipping: eq.preamp.is_some_and(|preamp| preamp > auto_preamp),
            changed: eq.changed(),
            curve,
            points: eq
                .gains
                .iter()
                .enumerate()
                .map(|(band, gain)| Point {
                    x: band_x(band),
                    y: gain_y(*gain),
                })
                .collect(),
        }
    }
}

impl SoundEffects {
    pub(crate) fn of(fx: &Fx, premium: bool) -> Self {
        Self {
            enabled: fx.enabled,
            preset: fx.preset,
            active: if fx.enabled && premium {
                fx.preset
            } else {
                EffectPreset::Off
            },
            locked: !premium,
            reverb: fx.reverb,
            room: fx.room,
            warmth: fx.warmth,
            eight_d: fx.eight_d,
            eight_d_hz: fx.eight_d_hz,
            bass_db: fx.bass_db,
        }
    }
}

impl SoundPresets {
    pub(crate) fn of(settings: &Settings) -> Self {
        let lang = Lang::parse(settings.language.code());
        let builtin = EQ_PRESETS.iter().map(|preset| EqPresetItem {
            id: preset.id.to_owned(),
            name: text(lang, &format!("eq.{}", preset.id)),
            own: false,
        });
        let own = settings
            .eq_custom_presets
            .iter()
            .map(|preset| EqPresetItem {
                id: preset.id.clone(),
                name: preset.name.clone(),
                own: true,
            });
        Self {
            items: builtin.chain(own).collect(),
            full: settings.eq_custom_presets.len() >= EQ_CUSTOM_PRESET_LIMIT,
        }
    }
}

impl SoundTokens {
    pub(crate) fn of(snapshot: &SoundSnapshot) -> Self {
        let tokens = sound_tokens(snapshot);
        Self {
            speaks: speaks_for_itself(&tokens),
            changed: shapes_sound(&tokens),
            tokens,
        }
    }
}
