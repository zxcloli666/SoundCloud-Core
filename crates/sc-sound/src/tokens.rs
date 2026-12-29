use serde::Serialize;

use crate::fx::EffectPreset;

const NEAR: f64 = 0.001;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(tag = "id", rename_all = "snake_case")]
pub enum SoundToken {
    Fx { preset: EffectPreset },
    Sleep,
    Rate { rate: f64, text: String },
    Pitch { semitones: f64, text: String },
    Loop,
    Eq,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundSnapshot {
    pub fx: Option<EffectPreset>,
    pub eq: bool,
    pub rate: f64,
    pub pitch: Option<f64>,
    pub sleep: bool,
    pub looped: bool,
}

impl SoundSnapshot {
    pub fn quiet() -> Self {
        Self {
            fx: None,
            eq: false,
            rate: 1.0,
            pitch: None,
            sleep: false,
            looped: false,
        }
    }
}

pub fn sound_tokens(snapshot: &SoundSnapshot) -> Vec<SoundToken> {
    let mut tokens = Vec::new();
    let rest_rate = snapshot.fx.map_or(1.0, EffectPreset::resting_rate);
    if let Some(preset) = snapshot.fx {
        tokens.push(SoundToken::Fx { preset });
    }
    if snapshot.sleep {
        tokens.push(SoundToken::Sleep);
    }
    if (snapshot.rate - rest_rate).abs() >= NEAR {
        tokens.push(SoundToken::Rate {
            rate: snapshot.rate,
            text: format_rate(snapshot.rate),
        });
    }
    if let Some(semitones) = snapshot.pitch.filter(|pitch| pitch.abs() >= NEAR) {
        tokens.push(SoundToken::Pitch {
            semitones,
            text: format_pitch(semitones),
        });
    }
    if snapshot.looped {
        tokens.push(SoundToken::Loop);
    }
    if snapshot.eq {
        tokens.push(SoundToken::Eq);
    }
    tokens
}

pub fn speaks_for_itself(tokens: &[SoundToken]) -> bool {
    tokens
        .iter()
        .any(|token| !matches!(token, SoundToken::Eq | SoundToken::Loop))
}

pub fn shapes_sound(tokens: &[SoundToken]) -> bool {
    tokens
        .iter()
        .any(|token| !matches!(token, SoundToken::Sleep | SoundToken::Loop))
}

pub fn format_rate(rate: f64) -> String {
    format!("{}x", rounded(rate, 100.0))
}

pub fn format_gain(gain: f64) -> String {
    let sign = if gain > 0.0 { "+" } else { "" };
    format!("{sign}{}", rounded(gain, 10.0))
}

pub fn format_pitch(semitones: f64) -> String {
    if semitones.abs() < NEAR {
        return "0".to_owned();
    }
    format_gain(semitones)
}

fn rounded(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale + 0.0
}
