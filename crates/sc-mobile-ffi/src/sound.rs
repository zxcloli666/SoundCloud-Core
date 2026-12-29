use std::sync::{Mutex, MutexGuard, PoisonError};

use sc_sound::{EqFileFormat, FxPatch, PitchMode, SoundController, SoundState, Speed, catalog};

use crate::dsp::MobileDsp;
use crate::error::MobileError;
use crate::sound_types::{
    MobileEqPointerResult, MobileSoundSnapshot, SoundInner, map_sound_err, parse_preset,
};

#[derive(uniffi::Object)]
pub struct MobileSound {
    inner: Mutex<SoundInner>,
}

impl MobileSound {
    fn lock_inner(&self) -> MutexGuard<'_, SoundInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileSound {
    #[uniffi::constructor]
    pub fn new(state_json: Option<String>) -> Result<Self, MobileError> {
        let state = match state_json {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<SoundState>(&raw)
                .map_err(|err| MobileError::InvalidArg {
                    reason: format!("invalid sound state json: {err}"),
                })?,
            _ => SoundState::default(),
        };
        let mut ctrl = SoundController::new(state);
        let last = ctrl.set_premium(false);
        Ok(Self {
            inner: Mutex::new(SoundInner {
                ctrl,
                last,
                premium: false,
                speed: Speed::default(),
            }),
        })
    }

    pub fn export_state_json(&self) -> Result<String, MobileError> {
        let guard = self.lock_inner();
        serde_json::to_string(guard.ctrl.state()).map_err(|err| MobileError::Internal {
            reason: err.to_string(),
        })
    }

    pub fn catalog_json(&self) -> Result<String, MobileError> {
        serde_json::to_string(&catalog()).map_err(|err| MobileError::Internal {
            reason: err.to_string(),
        })
    }

    pub fn set_premium(&self, premium: bool) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        guard.premium = premium;
        let out = guard.ctrl.set_premium(premium);
        guard.update(out)
    }

    pub fn set_track(&self, urn: Option<String>) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.set_track(urn);
        guard.update(out)
    }

    pub fn set_live_speed(&self, rate: f64, pitch: f64, manual_pitch: bool) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let speed = Speed {
            rate,
            pitch,
            pitch_mode: if manual_pitch {
                PitchMode::Manual
            } else {
                PitchMode::Auto
            },
        }
        .clamped();
        guard.speed = speed;
        let out = guard.ctrl.set_live_speed(speed);
        guard.update(out)
    }

    pub fn set_eq_enabled(&self, enabled: bool) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.set_eq_enabled(enabled);
        guard.update(out)
    }

    pub fn set_eq_band(&self, band: u32, gain: f64) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let out = guard
            .ctrl
            .set_eq_band(band as usize, gain)
            .map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn eq_pointer(
        &self,
        x: f64,
        y: f64,
        held: Option<u32>,
    ) -> Result<MobileEqPointerResult, MobileError> {
        let mut guard = self.lock_inner();
        let (band, out) = guard
            .ctrl
            .eq_pointer(x, y, held.map(|h| h as usize))
            .map_err(map_sound_err)?;
        let snapshot = guard.update(out);
        Ok(MobileEqPointerResult {
            band: band as u32,
            snapshot,
        })
    }

    pub fn set_eq_preamp(&self, preamp: Option<f64>) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.set_eq_preamp(preamp).map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn apply_eq_preset(&self, id: String) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.apply_eq_preset(&id).map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn reset_eq(&self) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.reset_eq();
        guard.update(out)
    }

    pub fn save_eq_preset(&self, name: String) -> Result<String, MobileError> {
        let mut guard = self.lock_inner();
        let (saved, out) = guard.ctrl.save_eq_preset(&name).map_err(map_sound_err)?;
        guard.update(out);
        Ok(saved.id)
    }

    pub fn delete_eq_preset(&self, id: String) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.delete_eq_preset(&id);
        guard.update(out)
    }

    pub fn import_eq(&self, text: String) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let (_, out) = guard.ctrl.import_eq(&text).map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn export_eq(&self, graphic: bool) -> String {
        let guard = self.lock_inner();
        let format = if graphic {
            EqFileFormat::Graphic
        } else {
            EqFileFormat::Apo
        };
        guard.ctrl.export_eq(format)
    }

    pub fn select_effect(&self, preset: String) -> Result<MobileSoundSnapshot, MobileError> {
        let parsed = parse_preset(&preset)?;
        let mut guard = self.lock_inner();
        let out = guard.ctrl.select_effect(parsed).map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn toggle_effects(&self) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.toggle_effects().map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn set_fx(&self, patch_json: String) -> Result<MobileSoundSnapshot, MobileError> {
        let patch = serde_json::from_str::<FxPatch>(&patch_json).map_err(|err| {
            MobileError::InvalidArg {
                reason: format!("invalid fx patch json: {err}"),
            }
        })?;
        let mut guard = self.lock_inner();
        let out = guard.ctrl.set_fx(patch).map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn remember_track(&self) -> Result<MobileSoundSnapshot, MobileError> {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.remember_track().map_err(map_sound_err)?;
        Ok(guard.update(out))
    }

    pub fn forget_track(&self) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.forget_track();
        guard.update(out)
    }

    pub fn reset_all(&self) -> MobileSoundSnapshot {
        let mut guard = self.lock_inner();
        let out = guard.ctrl.reset_all();
        guard.update(out)
    }

    pub fn apply_to_dsp(&self, dsp: &MobileDsp) -> MobileSoundSnapshot {
        let guard = self.lock_inner();
        dsp.apply_sound_params(guard.last.eq_params, guard.last.fx_settings, guard.premium);
        guard.snapshot()
    }
}
