use sc_rpc::RpcError;
use sc_sound::{EffectPreset, FxPatch, Speed};

use crate::sound::{Sound, locked};
use crate::speed::{apply_speed, speed_of};

impl Sound {
    pub fn select_effect(&self, preset: EffectPreset) -> Result<(), RpcError> {
        let live = speed_of(&self.0.player.now());
        self.change(|state| {
            if preset.needs_premium() && !state.premium {
                return Err(locked());
            }
            let (fx, speed) = state.fx().select(preset, live);
            state.put_fx(fx);
            if let Some(speed) = speed {
                apply_speed(speed, &self.0.player);
            }
            Ok(())
        })
    }

    pub fn toggle_effects(&self) -> Result<(), RpcError> {
        let live = speed_of(&self.0.player.now());
        self.change(|state| {
            let current = state.fx();
            if !current.enabled && !state.premium {
                return Err(locked());
            }
            let (fx, speed) = current.toggled(live);
            state.put_fx(fx);
            if let Some(speed) = speed {
                apply_speed(speed, &self.0.player);
            }
            Ok(())
        })
    }

    pub fn set_fx(&self, patch: FxPatch) -> Result<(), RpcError> {
        let live = speed_of(&self.0.player.now());
        self.change(|state| {
            if !state.premium {
                return Err(locked());
            }
            let fx = state.fx().manual(patch, live);
            state.put_fx(fx);
            Ok(())
        })
    }

    pub fn reset(&self) -> Result<(), RpcError> {
        let live = speed_of(&self.0.player.now());
        self.change(|state| {
            let (fx, restore) = state.fx().select(EffectPreset::Off, live);
            state.put_fx(fx);
            let rested = Speed {
                rate: 1.0,
                pitch: 0.0,
                pitch_mode: restore.map_or(live.pitch_mode, |restore| restore.pitch_mode),
            };
            apply_speed(rested, &self.0.player);
            let eq = state.eq().switched(false);
            state.put_eq(eq, &self.0.settings)
        })
    }
}
