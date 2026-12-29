use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{FilePicker, Slice};
use sc_audio::Engine;
use sc_audio::effects::Settings as EngineFx;
use sc_auth::Auth;
use sc_player::{PitchMode, Player};
use sc_rpc::RpcError;
use sc_settings::{EQ_BAND_COUNT, Settings, SettingsHandle};
use sc_sound::{Equalizer, Fx, SoundSnapshot, Tracks};
use sc_store::{Doc, Error as StoreError};

use crate::speed::Live;
use crate::view::{SoundEffects, SoundEq, SoundPresets, SoundTokens, SoundTrack};

pub const LOCKED: &str = "premium";

type EngineEq = (bool, [f64; EQ_BAND_COUNT], Option<f64>);

pub(crate) struct State {
    pub fx: Fx,
    pub tracks: Tracks,
    pub settings: Settings,
    pub live: Live,
    pub premium: bool,
    pub sleep: bool,
    pub pushed: Pushed,
}

#[derive(Default)]
pub(crate) struct Pushed {
    eq: Option<EngineEq>,
    fx: Option<EngineFx>,
    premium: Option<bool>,
}

pub(crate) struct Slices {
    pub eq: Slice<SoundEq>,
    pub effects: Slice<SoundEffects>,
    pub presets: Slice<SoundPresets>,
    pub track: Slice<SoundTrack>,
    pub tokens: Slice<SoundTokens>,
}

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub engine: Engine,
    pub player: Player,
    pub settings: SettingsHandle,
    pub auth: Auth,
    pub effects: Doc<Fx>,
    pub tracks: Doc<Tracks>,
    pub slices: Slices,
    pub picker: Arc<dyn FilePicker>,
}

#[derive(Clone)]
pub struct Sound(pub(crate) Arc<Inner>);

pub(crate) fn eq_of_settings(settings: &Settings) -> Equalizer {
    Equalizer {
        enabled: settings.eq_enabled,
        gains: settings.eq_gains,
        preset: settings.eq_preset.clone(),
        preamp: settings.eq_preamp,
    }
}

pub(crate) fn write_eq_settings(eq: &Equalizer, settings: &mut Settings) {
    settings.eq_enabled = eq.enabled;
    settings.eq_gains = eq.gains;
    settings.eq_preset = eq.preset.clone();
    settings.eq_preamp = eq.preamp;
}

impl State {
    pub(crate) fn eq(&self) -> Equalizer {
        let own = &self.settings.eq_custom_presets;
        match self.tracks.current() {
            Some(sound) => sound.eq.known(own),
            None => eq_of_settings(&self.settings).known(own),
        }
    }

    pub(crate) fn fx(&self) -> Fx {
        self.tracks.current().map_or(self.fx, |sound| sound.fx)
    }

    pub(crate) fn put_fx(&mut self, fx: Fx) {
        match self.tracks.current_mut() {
            Some(sound) => sound.fx = fx,
            None => self.fx = fx,
        }
    }

    pub(crate) fn put_eq(
        &mut self,
        eq: Equalizer,
        settings: &SettingsHandle,
    ) -> Result<(), RpcError> {
        if let Some(sound) = self.tracks.current_mut() {
            sound.eq = eq;
            return Ok(());
        }
        let ((), next) = settings
            .update(|settings| {
                write_eq_settings(&eq, settings);
                Ok(())
            })
            .map_err(bad)?;
        self.settings = next;
        Ok(())
    }

    pub(crate) fn snapshot(&self) -> SoundSnapshot {
        let fx = self.fx();
        let speed = self.live.speed;
        SoundSnapshot {
            fx: (self.premium && fx.enabled && fx.preset.needs_premium()).then_some(fx.preset),
            eq: self.eq().enabled,
            rate: speed.rate,
            pitch: (speed.pitch_mode == PitchMode::Manual).then_some(speed.pitch),
            sleep: self.sleep,
            looped: self.live.ab_loop.is_some(),
        }
    }
}

impl Sound {
    pub(crate) fn set_sleep(&self, on: bool) {
        self.change(|state| state.sleep = on);
    }

    pub fn eq(&self) -> Equalizer {
        lock(&self.0.state).eq()
    }

    pub fn fx(&self) -> Fx {
        lock(&self.0.state).fx()
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.effects.flush().await?;
        self.0.tracks.flush().await
    }

    pub(crate) fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = lock(&self.0.state);
        let out = change(&mut state);
        self.publish(&mut state);
        out
    }

    fn publish(&self, state: &mut State) {
        let inner = &self.0;
        let eq = state.eq();
        let fx = state.fx();
        if state.pushed.premium != Some(state.premium) {
            inner.engine.set_premium(state.premium);
            state.pushed.premium = Some(state.premium);
        }
        if state.pushed.eq != Some(eq.engine()) {
            inner.engine.set_eq(eq.enabled, &eq.gains, eq.preamp);
            state.pushed.eq = Some(eq.engine());
        }
        let fx_raw = to_engine_fx(fx.engine());
        if state.pushed.fx != Some(fx_raw) {
            inner.engine.set_effects(fx_raw);
            state.pushed.fx = Some(fx_raw);
        }
        let slices = &inner.slices;
        let shown = slices.eq.read(|known| {
            known.enabled == eq.enabled
                && known.gains == eq.gains
                && known.preset == eq.preset
                && known.preamp == eq.preamp
        });
        if !shown {
            slices.eq.set(SoundEq::of(&eq));
        }
        renew(&slices.effects, SoundEffects::of(&fx, state.premium));
        renew(&slices.presets, SoundPresets::of(&state.settings));
        let saved = state
            .live
            .track
            .as_ref()
            .is_some_and(|urn| state.tracks.overrides.contains_key(urn));
        renew(&slices.track, SoundTrack { saved });
        renew(&slices.tokens, SoundTokens::of(&state.snapshot()));
        if inner.effects.read(|known| *known != state.fx) {
            inner.effects.set(state.fx);
        }
        if inner.tracks.read(|known| *known != state.tracks) {
            inner.tracks.set(state.tracks.clone());
        }
    }
}

fn to_engine_fx(fx: sc_sound::FxSettings) -> EngineFx {
    EngineFx {
        reverb: fx.reverb,
        room: fx.room,
        warmth: fx.warmth,
        eight_d: fx.eight_d,
        eight_d_hz: fx.eight_d_hz,
        bass_db: fx.bass_db,
    }
}

fn renew<T: serde::Serialize + PartialEq>(slice: &Slice<T>, view: T) {
    if slice.read(|known| *known != view) {
        slice.set(view);
    }
}

pub(crate) fn bad(message: String) -> RpcError {
    RpcError::new(RpcError::BAD_ARGS, message)
}

pub(crate) fn locked() -> RpcError {
    RpcError::new(LOCKED, "effects need STAR")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
