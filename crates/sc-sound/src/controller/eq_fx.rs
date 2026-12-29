use crate::curve::{band_at, gain_at};
use crate::fx::{EffectPreset, FxPatch};
use crate::presets::{EqCustomPreset, keep_custom_preset};
use crate::transfer::{EqFileFormat, EqImported, export_eq_text, import_eq_text};

use super::{SoundController, SoundError, SoundOutput};

impl SoundController {
    pub fn set_eq_enabled(&mut self, on: bool) -> SoundOutput {
        let next = self.eq().switched(on);
        self.put_eq(next);
        self.output(None)
    }

    pub fn set_eq_band(&mut self, band: usize, gain: f64) -> Result<SoundOutput, SoundError> {
        let next = self.eq().band(band, gain).map_err(SoundError::BadArgs)?;
        self.put_eq(next);
        Ok(self.output(None))
    }

    pub fn eq_pointer(
        &mut self,
        x: f64,
        y: f64,
        held: Option<usize>,
    ) -> Result<(usize, SoundOutput), SoundError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(SoundError::BadArgs("eq pointer must be finite".to_owned()));
        }
        let band = held.unwrap_or_else(|| band_at(x));
        let out = self.set_eq_band(band, gain_at(y))?;
        Ok((band, out))
    }

    pub fn set_eq_preamp(&mut self, preamp: Option<f64>) -> Result<SoundOutput, SoundError> {
        let next = self.eq().preamp(preamp).map_err(SoundError::BadArgs)?;
        self.put_eq(next);
        Ok(self.output(None))
    }

    pub fn apply_eq_preset(&mut self, id: &str) -> Result<SoundOutput, SoundError> {
        let next = self
            .eq()
            .preset(id, &self.state.custom_presets)
            .map_err(SoundError::BadArgs)?;
        self.put_eq(next);
        Ok(self.output(None))
    }

    pub fn reset_eq(&mut self) -> SoundOutput {
        let next = self.eq().flat();
        self.put_eq(next);
        self.output(None)
    }

    pub fn save_eq_preset(
        &mut self,
        name: &str,
    ) -> Result<(EqCustomPreset, SoundOutput), SoundError> {
        let eq = self.eq();
        let saved = keep_custom_preset(&mut self.state.custom_presets, name, eq.gains, eq.preamp)
            .map_err(SoundError::BadArgs)?;
        self.put_eq(eq.named(&saved.id));
        Ok((saved, self.output(None)))
    }

    pub fn delete_eq_preset(&mut self, id: &str) -> SoundOutput {
        self.state.custom_presets.retain(|preset| preset.id != id);
        self.output(None)
    }

    pub fn import_eq(&mut self, text: &str) -> Result<(EqImported, SoundOutput), SoundError> {
        let imported = import_eq_text(text).map_err(SoundError::NoFilters)?;
        let next = self.eq().imported(imported.gains, imported.preamp);
        self.put_eq(next);
        Ok((imported, self.output(None)))
    }

    pub fn export_eq(&self, format: EqFileFormat) -> String {
        let eq = self.eq();
        export_eq_text(&eq.gains, eq.preamp, format)
    }

    pub fn select_effect(&mut self, preset: EffectPreset) -> Result<SoundOutput, SoundError> {
        if preset.needs_premium() && !self.premium {
            return Err(SoundError::PremiumRequired);
        }
        let (fx, speed) = self.fx().select(preset, self.live_speed);
        self.put_fx(fx);
        if let Some(speed) = speed {
            self.live_speed = speed;
        }
        Ok(self.output(speed))
    }

    pub fn toggle_effects(&mut self) -> Result<SoundOutput, SoundError> {
        let current = self.fx();
        if !current.enabled && !self.premium {
            return Err(SoundError::PremiumRequired);
        }
        let (fx, speed) = current.toggled(self.live_speed);
        self.put_fx(fx);
        if let Some(speed) = speed {
            self.live_speed = speed;
        }
        Ok(self.output(speed))
    }

    pub fn set_fx(&mut self, patch: FxPatch) -> Result<SoundOutput, SoundError> {
        if !self.premium {
            return Err(SoundError::PremiumRequired);
        }
        let fx = self.fx().manual(patch, self.live_speed);
        self.put_fx(fx);
        Ok(self.output(None))
    }
}
