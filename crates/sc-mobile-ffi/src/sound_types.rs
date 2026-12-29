use sc_sound::{EffectPreset, SoundController, SoundError, SoundOutput, Speed};

use crate::error::MobileError;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileSoundSnapshot {
    pub eq_enabled: bool,
    pub fx_active: bool,
    pub speed_rate: f64,
    pub speed_pitch: f64,
    pub track_saved: bool,
    pub eq_preset: String,
    pub fx_preset: String,
    pub eq_gains: Vec<f64>,
    pub eq_preamp: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileEqPointerResult {
    pub band: u32,
    pub snapshot: MobileSoundSnapshot,
}

pub(crate) struct SoundInner {
    pub ctrl: SoundController,
    pub last: SoundOutput,
    pub premium: bool,
    pub speed: Speed,
}

impl SoundInner {
    pub fn update(&mut self, out: SoundOutput) -> MobileSoundSnapshot {
        if let Some(next) = out.speed_change {
            self.speed = next;
        }
        self.last = out;
        self.snapshot()
    }

    pub fn snapshot(&self) -> MobileSoundSnapshot {
        MobileSoundSnapshot {
            eq_enabled: self.last.eq.enabled,
            fx_active: !self.last.fx_settings.is_idle(),
            speed_rate: self.speed.rate,
            speed_pitch: self.speed.pitch,
            track_saved: self.last.track_saved,
            eq_preset: self.last.eq.preset.clone(),
            fx_preset: preset_id(self.last.fx.preset).to_owned(),
            eq_gains: self.last.eq.gains.to_vec(),
            eq_preamp: self.last.eq.preamp,
        }
    }
}

pub(crate) fn map_sound_err(err: SoundError) -> MobileError {
    match err {
        SoundError::PremiumRequired => MobileError::PremiumRequired,
        SoundError::BadArgs(reason) | SoundError::NoFilters(reason) => {
            MobileError::InvalidArg { reason }
        }
    }
}

pub(crate) fn parse_preset(raw: &str) -> Result<EffectPreset, MobileError> {
    match raw {
        "off" => Ok(EffectPreset::Off),
        "slowed_reverb" | "slowedReverb" => Ok(EffectPreset::SlowedReverb),
        "sped_up" | "spedUp" => Ok(EffectPreset::SpedUp),
        "eight_d" | "eightD" => Ok(EffectPreset::EightD),
        "bass" => Ok(EffectPreset::Bass),
        "custom" => Ok(EffectPreset::Custom),
        _ => Err(MobileError::InvalidArg {
            reason: format!("unknown effect preset: {raw}"),
        }),
    }
}

fn preset_id(preset: EffectPreset) -> &'static str {
    match preset {
        EffectPreset::Off => "off",
        EffectPreset::SlowedReverb => "slowed_reverb",
        EffectPreset::SpedUp => "sped_up",
        EffectPreset::EightD => "eight_d",
        EffectPreset::Bass => "bass",
        EffectPreset::Custom => "custom",
    }
}
