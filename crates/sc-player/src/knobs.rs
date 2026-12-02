use crate::ab;
use crate::player::Player;
use crate::sound::{
    RATE_DEFAULT, VOLUME_DEFAULT, VOLUME_START, clamp_pitch, clamp_rate, clamp_volume,
};
use crate::types::{AbBound, Action, PitchMode, PlaybackQuality, PlaybackSource};

impl Player {
    pub fn set_volume(&self, volume: f64) {
        let Some(volume) = clamp_volume(volume) else {
            return;
        };
        self.change(|state| {
            if volume == 0 && state.volume > 0 {
                state.volume_before_mute = state.volume;
            }
            state.volume = volume;
        });
    }

    pub fn reset_volume(&self) {
        self.change(|state| state.volume = VOLUME_DEFAULT);
    }

    pub fn toggle_mute(&self) {
        self.change(|state| {
            if state.volume > 0 {
                state.volume_before_mute = state.volume;
                state.volume = 0;
            } else if state.volume_before_mute > 0 {
                state.volume = state.volume_before_mute;
            } else {
                state.volume = VOLUME_START;
            }
        });
    }

    pub fn set_rate(&self, rate: f64) {
        if self.allowed(Action::Control) {
            self.change(|state| state.rate = clamp_rate(rate));
        }
    }

    pub fn reset_rate(&self) {
        if self.allowed(Action::Control) {
            self.change(|state| state.rate = RATE_DEFAULT);
        }
    }

    pub fn set_pitch(&self, semitones: f64) {
        self.change(|state| {
            state.pitch = clamp_pitch(semitones);
            state.pitch_mode = PitchMode::Manual;
        });
    }

    pub fn reset_pitch(&self) {
        self.change(|state| state.pitch = 0.0);
    }

    pub fn set_pitch_mode(&self, mode: PitchMode) {
        self.change(|state| state.pitch_mode = mode);
    }

    pub fn set_speed(&self, rate: f64, pitch: f64, mode: PitchMode) {
        if self.allowed(Action::Control) {
            self.change(|state| {
                state.rate = clamp_rate(rate);
                state.pitch = clamp_pitch(pitch);
                state.pitch_mode = mode;
            });
        }
    }

    pub fn ab_cycle(&self, pos: f64) {
        if self.allowed(Action::Control) {
            self.change(|state| state.ab_loop = ab::cycle(state.ab_loop, pos));
        }
    }

    pub fn ab_nudge(&self, bound: AbBound, value: f64) {
        if self.allowed(Action::Control) {
            self.change(|state| state.ab_loop = ab::nudge(state.ab_loop, bound, value));
        }
    }

    pub fn ab_clear(&self) {
        self.change(|state| state.ab_loop = None);
    }

    pub fn set_transport(&self, quality: Option<PlaybackQuality>, source: Option<PlaybackSource>) {
        self.change(|state| {
            state.quality = quality;
            state.source = source;
        });
    }
}
