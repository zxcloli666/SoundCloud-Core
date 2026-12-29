use sc_dsp::{EqParams, eq as dsp_eq};
use serde::{Deserialize, Serialize};

use crate::curve::clamp_gain;
use crate::presets::{EQ_BAND_COUNT, EQ_PREAMP_MAX, EQ_PREAMP_MIN, EQ_PRESETS, EqCustomPreset};

pub const FLAT: &str = "flat";
pub const CUSTOM: &str = "custom";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Equalizer {
    pub enabled: bool,
    pub gains: [f64; EQ_BAND_COUNT],
    pub preset: String,
    pub preamp: Option<f64>,
}

impl Default for Equalizer {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.0; EQ_BAND_COUNT],
            preset: FLAT.to_owned(),
            preamp: None,
        }
    }
}

impl Equalizer {
    pub fn switched(&self, on: bool) -> Self {
        Self {
            enabled: on,
            ..self.clone()
        }
    }

    pub fn band(&self, band: usize, gain: f64) -> Result<Self, String> {
        if band >= EQ_BAND_COUNT {
            return Err(format!("eq band {band} is out of 0..{EQ_BAND_COUNT}"));
        }
        if !gain.is_finite() {
            return Err("eq gain must be finite".to_owned());
        }
        let mut gains = self.gains;
        gains[band] = clamp_gain(gain);
        Ok(Self {
            enabled: true,
            gains,
            preset: CUSTOM.to_owned(),
            preamp: self.preamp,
        })
    }

    pub fn preamp(&self, preamp: Option<f64>) -> Result<Self, String> {
        let Some(preamp) = preamp else {
            return Ok(Self {
                preamp: None,
                ..self.clone()
            });
        };
        if !preamp.is_finite() {
            return Err("eq preamp must be finite".to_owned());
        }
        Ok(Self {
            enabled: true,
            preamp: Some(preamp.clamp(EQ_PREAMP_MIN, EQ_PREAMP_MAX)),
            ..self.clone()
        })
    }

    pub fn preset(&self, id: &str, own: &[EqCustomPreset]) -> Result<Self, String> {
        if let Some(builtin) = EQ_PRESETS.iter().find(|preset| preset.id == id) {
            return Ok(Self {
                enabled: true,
                gains: builtin.gains,
                preset: builtin.id.to_owned(),
                preamp: None,
            });
        }
        let Some(custom) = own.iter().find(|preset| preset.id == id) else {
            return Err(format!("unknown eq preset {id}"));
        };
        Ok(Self {
            enabled: true,
            gains: custom.gains,
            preset: custom.id.clone(),
            preamp: custom.preamp,
        })
    }

    pub fn flat(&self) -> Self {
        Self {
            enabled: self.enabled,
            gains: [0.0; EQ_BAND_COUNT],
            preset: FLAT.to_owned(),
            preamp: None,
        }
    }

    pub fn imported(&self, gains: [f64; EQ_BAND_COUNT], preamp: Option<f64>) -> Self {
        Self {
            enabled: true,
            gains,
            preset: CUSTOM.to_owned(),
            preamp: preamp.map(|preamp| preamp.clamp(EQ_PREAMP_MIN, EQ_PREAMP_MAX)),
        }
    }

    pub fn named(&self, id: &str) -> Self {
        Self {
            preset: id.to_owned(),
            ..self.clone()
        }
    }

    pub fn known(&self, own: &[EqCustomPreset]) -> Self {
        let known = self.preset == CUSTOM
            || EQ_PRESETS.iter().any(|preset| preset.id == self.preset)
            || own.iter().any(|preset| preset.id == self.preset);
        if known {
            self.clone()
        } else {
            self.named(CUSTOM)
        }
    }

    pub fn changed(&self) -> bool {
        self.preamp.is_some() || self.gains.iter().any(|gain| *gain != 0.0)
    }

    pub fn engine(&self) -> (bool, [f64; EQ_BAND_COUNT], Option<f64>) {
        (self.enabled, self.gains, self.preamp)
    }

    pub fn to_dsp_params(&self) -> EqParams {
        let gains = dsp_eq::band_gains(&self.gains);
        EqParams {
            enabled: self.enabled,
            gains,
            preamp: dsp_eq::resolve_preamp(&gains, self.preamp),
        }
    }
}
