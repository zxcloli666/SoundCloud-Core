use std::path::Path;

use sc_player::PitchMode;
use serde::Deserialize;
use serde_json::Value;

use crate::fx::{EffectPreset, Fx, FxPatch};
use crate::speed::Speed;

const FILE: &str = "sc-effects.json";
const VERSION: u32 = 1;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct OldFx {
    enabled: bool,
    preset: Option<Value>,
    restore: Option<OldSpeed>,
    reverb: Option<f64>,
    room: Option<f64>,
    eight_d: Option<bool>,
    eight_d_hz: Option<f64>,
    bass_db: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldSpeed {
    rate: f64,
    #[serde(default)]
    pitch_mode: Option<PitchMode>,
    #[serde(default)]
    pitch: Option<f64>,
}

pub(crate) fn import(data_dir: &Path) -> Option<Fx> {
    let doc = super::read(data_dir, FILE)?;
    if doc.version != VERSION {
        tracing::info!(
            version = doc.version,
            "[Sound] old effects file version is not imported"
        );
        return None;
    }
    match serde_json::from_value::<OldFx>(doc.state) {
        Ok(old) => {
            tracing::info!("[Sound] effects imported from the old app file");
            Some(old.into_fx())
        }
        Err(error) => {
            tracing::warn!(%error, "[Sound] old effects state does not parse");
            None
        }
    }
}

impl OldFx {
    pub(super) fn into_fx(self) -> Fx {
        let preset = self
            .preset
            .and_then(|raw| serde_json::from_value::<EffectPreset>(raw).ok())
            .unwrap_or_default();
        let patch = FxPatch {
            reverb: self.reverb,
            room: self.room,
            warmth: None,
            eight_d: self.eight_d,
            eight_d_hz: self.eight_d_hz,
            bass_db: self.bass_db,
        };
        Fx {
            enabled: self.enabled,
            preset,
            restore: self.restore.and_then(OldSpeed::into_speed),
            ..Fx::default().patched(patch)
        }
    }
}

impl OldSpeed {
    fn into_speed(self) -> Option<Speed> {
        let speed = Speed {
            rate: self.rate,
            pitch: self.pitch.unwrap_or(0.0),
            pitch_mode: self.pitch_mode.unwrap_or_default(),
        };
        speed.rate.is_finite().then(|| speed.clamped())
    }
}
