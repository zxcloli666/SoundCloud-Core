mod eq_fx;
mod track;

use sc_dsp::{EqParams, FxSettings};
use serde::{Deserialize, Serialize};

use crate::eq::Equalizer;
use crate::fx::{EffectPreset, Fx};
use crate::presets::EqCustomPreset;
use crate::speed::{PitchMode, Speed};
use crate::tokens::{SoundSnapshot, SoundToken, sound_tokens};
use crate::track::Tracks;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundError {
    PremiumRequired,
    BadArgs(String),
    NoFilters(String),
}

impl std::fmt::Display for SoundError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PremiumRequired => write!(f, "effects need STAR"),
            Self::BadArgs(msg) | Self::NoFilters(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for SoundError {}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub struct SoundState {
    pub eq: Equalizer,
    pub fx: Fx,
    pub custom_presets: Vec<EqCustomPreset>,
    pub tracks: Tracks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoundOutput {
    pub eq: Equalizer,
    pub fx: Fx,
    pub eq_params: EqParams,
    pub fx_settings: FxSettings,
    pub speed_change: Option<Speed>,
    pub track_saved: bool,
    pub tokens: Vec<SoundToken>,
}

#[derive(Debug, Clone)]
pub struct SoundController {
    pub(super) state: SoundState,
    pub(super) premium: bool,
    pub(super) current_track: Option<String>,
    pub(super) live_speed: Speed,
    sleep: bool,
    looped: bool,
}

impl Default for SoundController {
    fn default() -> Self {
        Self::new(SoundState::default())
    }
}

impl SoundController {
    pub fn new(state: SoundState) -> Self {
        Self {
            state,
            premium: false,
            current_track: None,
            live_speed: Speed::default(),
            sleep: false,
            looped: false,
        }
    }

    pub fn state(&self) -> &SoundState {
        &self.state
    }

    pub fn into_state(self) -> SoundState {
        self.state
    }

    pub fn eq(&self) -> Equalizer {
        match self.state.tracks.current() {
            Some(sound) => sound.eq.known(&self.state.custom_presets),
            None => self.state.eq.known(&self.state.custom_presets),
        }
    }

    pub fn fx(&self) -> Fx {
        self.state
            .tracks
            .current()
            .map_or(self.state.fx, |sound| sound.fx)
    }

    pub fn set_premium(&mut self, premium: bool) -> SoundOutput {
        self.premium = premium;
        self.output(None)
    }

    pub fn set_sleep(&mut self, on: bool) -> SoundOutput {
        self.sleep = on;
        self.output(None)
    }

    pub fn set_looped(&mut self, looped: bool) -> SoundOutput {
        self.looped = looped;
        self.output(None)
    }

    pub fn reset_all(&mut self) -> SoundOutput {
        let (fx, restore) = self.fx().select(EffectPreset::Off, self.live_speed);
        self.put_fx(fx);
        let rested = Speed {
            rate: 1.0,
            pitch: 0.0,
            pitch_mode: restore.map_or(self.live_speed.pitch_mode, |r| r.pitch_mode),
        };
        self.live_speed = rested;
        let eq = self.eq().switched(false);
        self.put_eq(eq);
        self.output(Some(rested))
    }

    pub(super) fn put_eq(&mut self, eq: Equalizer) {
        if let Some(sound) = self.state.tracks.current_mut() {
            sound.eq = eq;
        } else {
            self.state.eq = eq;
        }
    }

    pub(super) fn put_fx(&mut self, fx: Fx) {
        if let Some(sound) = self.state.tracks.current_mut() {
            sound.fx = fx;
        } else {
            self.state.fx = fx;
        }
    }

    pub(super) fn output(&self, speed_change: Option<Speed>) -> SoundOutput {
        let eq = self.eq();
        let fx = self.fx();
        let fx_settings = if self.premium {
            fx.engine()
        } else {
            FxSettings::default()
        };
        let snapshot = SoundSnapshot {
            fx: (self.premium && fx.enabled && fx.preset.needs_premium()).then_some(fx.preset),
            eq: eq.enabled,
            rate: self.live_speed.rate,
            pitch: (self.live_speed.pitch_mode == PitchMode::Manual)
                .then_some(self.live_speed.pitch),
            sleep: self.sleep,
            looped: self.looped,
        };
        let track_saved = self
            .current_track
            .as_ref()
            .is_some_and(|urn| self.state.tracks.overrides.contains_key(urn));
        SoundOutput {
            eq_params: eq.to_dsp_params(),
            fx_settings,
            eq,
            fx,
            speed_change,
            track_saved,
            tokens: sound_tokens(&snapshot),
        }
    }
}
