use sc_rpc::RpcError;
use sc_settings::{EqCustomPreset, keep_custom_preset};

use crate::curve::{band_at, gain_at};
use crate::eq::Equalizer;
use crate::sound::{Sound, bad};

impl Sound {
    pub fn set_eq_enabled(&self, on: bool) -> Result<(), RpcError> {
        self.edit_eq(|eq, _| Ok(eq.switched(on)))
    }

    pub fn set_eq_band(&self, band: usize, gain: f64) -> Result<(), RpcError> {
        self.edit_eq(|eq, _| eq.band(band, gain))
    }

    pub fn eq_pointer(&self, x: f64, y: f64, held: Option<usize>) -> Result<usize, RpcError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(bad("eq pointer must be finite".to_owned()));
        }
        let band = held.unwrap_or_else(|| band_at(x));
        self.set_eq_band(band, gain_at(y))?;
        Ok(band)
    }

    pub fn set_eq_preamp(&self, preamp: Option<f64>) -> Result<(), RpcError> {
        self.edit_eq(|eq, _| eq.preamp(preamp))
    }

    pub fn apply_eq_preset(&self, id: &str) -> Result<(), RpcError> {
        self.edit_eq(|eq, own| eq.preset(id, own))
    }

    pub fn reset_eq(&self) -> Result<(), RpcError> {
        self.edit_eq(|eq, _| Ok(eq.flat()))
    }

    pub fn save_eq_preset(&self, name: &str) -> Result<EqCustomPreset, RpcError> {
        self.change(|state| {
            let eq = state.eq();
            let global = state.tracks.current().is_none();
            let (saved, next) = self
                .0
                .settings
                .update(|settings| {
                    let saved = keep_custom_preset(
                        &mut settings.eq_custom_presets,
                        name,
                        eq.gains,
                        eq.preamp,
                    )?;
                    if global {
                        settings.eq_preset = saved.id.clone();
                    }
                    Ok(saved)
                })
                .map_err(bad)?;
            state.settings = next;
            if let Some(sound) = state.tracks.current_mut() {
                sound.eq = eq.named(&saved.id);
            }
            Ok(saved)
        })
    }

    pub fn delete_eq_preset(&self, id: &str) -> Result<(), RpcError> {
        self.change(|state| {
            let ((), next) = self
                .0
                .settings
                .update(|settings| {
                    settings.eq_custom_presets.retain(|preset| preset.id != id);
                    Ok(())
                })
                .map_err(bad)?;
            state.settings = next;
            Ok(())
        })
    }

    pub(crate) fn edit_eq(
        &self,
        edit: impl FnOnce(&Equalizer, &[EqCustomPreset]) -> Result<Equalizer, String>,
    ) -> Result<(), RpcError> {
        self.change(|state| {
            let next = edit(&state.eq(), &state.settings.eq_custom_presets).map_err(bad)?;
            state.put_eq(next, &self.0.settings)
        })
    }
}
