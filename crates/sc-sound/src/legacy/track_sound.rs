use std::collections::BTreeMap;
use std::path::Path;

use sc_player::PitchMode;
use sc_settings::{EQ_PREAMP_MAX, EQ_PREAMP_MIN};
use serde::Deserialize;
use serde_json::Value;

use super::effects::OldFx;
use crate::eq::{CUSTOM, Equalizer};
use crate::fx::Fx;
use crate::speed::Speed;
use crate::track::{Active, TrackSound, Tracks};

const FILE: &str = "sc-track-sound.json";
const FIRST_VERSION: u32 = 1;
const FX_VERSION: u32 = 2;

pub(crate) struct Imported {
    pub tracks: Tracks,
    pub baseline_eq: Option<Equalizer>,
    pub baseline_fx: Option<Fx>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Old {
    overrides: BTreeMap<String, Value>,
    active: Option<OldActive>,
}

#[derive(Deserialize)]
struct OldActive {
    urn: String,
    baseline: Value,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct OldSound {
    rate: Option<f64>,
    pitch: Option<f64>,
    pitch_mode: Option<PitchMode>,
    eq_enabled: bool,
    eq_gains: Vec<f64>,
    eq_preset: Option<String>,
    eq_preamp: Option<f64>,
    fx: Option<OldFx>,
    used_at: Option<f64>,
}

pub(crate) fn import(data_dir: &Path, global_fx: Fx) -> Option<Imported> {
    let doc = super::read(data_dir, FILE)?;
    if doc.version != FIRST_VERSION && doc.version != FX_VERSION {
        tracing::info!(
            version = doc.version,
            "[Sound] old track sound file version is not imported"
        );
        return None;
    }
    let old: Old = match serde_json::from_value(doc.state) {
        Ok(old) => old,
        Err(error) => {
            tracing::warn!(%error, "[Sound] old track sound state does not parse");
            return None;
        }
    };
    let with_fx = doc.version == FX_VERSION;
    let mut tracks = Tracks::default();
    for (urn, raw) in old.overrides {
        let Ok(sound) = serde_json::from_value::<OldSound>(raw) else {
            continue;
        };
        tracks.overrides.insert(urn, sound.into_track(global_fx));
    }
    tracks.trim("");
    let active = old.active.and_then(|active| {
        let baseline = serde_json::from_value::<OldSound>(active.baseline).ok()?;
        Some((active.urn, baseline))
    });
    let Some((urn, baseline)) = active else {
        return Some(Imported {
            tracks,
            baseline_eq: None,
            baseline_fx: None,
        });
    };
    tracing::info!("[Sound] per-track sound imported from the old app file");
    tracks.active = Some(Active {
        urn,
        baseline: baseline.speed(),
    });
    let baseline_eq = Some(baseline.equalizer());
    let baseline_fx = baseline.fx.filter(|_| with_fx).map(OldFx::into_fx);
    Some(Imported {
        tracks,
        baseline_eq,
        baseline_fx,
    })
}

impl OldSound {
    fn into_track(self, global_fx: Fx) -> TrackSound {
        TrackSound {
            speed: self.speed(),
            eq: self.equalizer(),
            fx: self.fx.map_or(global_fx, OldFx::into_fx),
            used_at: self
                .used_at
                .filter(|at| at.is_finite() && *at > 0.0)
                .map_or(0, |at| at as u64),
        }
    }

    fn speed(&self) -> Speed {
        Speed {
            rate: self.rate.unwrap_or(1.0),
            pitch: self.pitch.unwrap_or(0.0),
            pitch_mode: self.pitch_mode.unwrap_or_default(),
        }
        .clamped()
    }

    fn equalizer(&self) -> Equalizer {
        Equalizer {
            enabled: self.eq_enabled,
            gains: sc_audio::eq::band_gains(&self.eq_gains),
            preset: self.eq_preset.clone().unwrap_or_else(|| CUSTOM.to_owned()),
            preamp: self
                .eq_preamp
                .filter(|preamp| preamp.is_finite())
                .map(|preamp| preamp.clamp(EQ_PREAMP_MIN, EQ_PREAMP_MAX)),
        }
    }
}
