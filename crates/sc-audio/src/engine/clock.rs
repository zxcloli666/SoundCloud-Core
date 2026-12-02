use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use rodio::Player;

use super::Engine;
use super::core::Core;
use crate::crossfade;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

impl Core {
    pub fn current_rate(&self) -> f64 {
        (*self.playback_rate.lock().unwrap() as f64).max(0.01)
    }

    pub fn source_pos(&self, player: &Player) -> f64 {
        let rate = self.current_rate();
        let (source_anchor, output_anchor) = *self.pos_anchor.lock().unwrap();
        (source_anchor + (player.get_pos().as_secs_f64() - output_anchor) * rate).max(0.0)
    }

    pub fn set_pos_anchor(&self, source: f64, output: f64) {
        *self.pos_anchor.lock().unwrap() = (source.max(0.0), output.max(0.0));
    }

    pub fn main_volume(&self) -> f32 {
        *self.volume.lock().unwrap() * crossfade::incoming_gain(self)
    }

    pub fn is_audible(&self) -> bool {
        self.player
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|player| !player.is_paused() && !player.empty())
    }
}

impl Engine {
    pub fn position(&self) -> f64 {
        let core = &self.core;
        core.player
            .lock()
            .unwrap()
            .as_ref()
            .map(|player| core.source_pos(player))
            .unwrap_or(0.0)
    }

    pub fn duration(&self) -> Option<f64> {
        *self.core.duration.lock().unwrap()
    }

    pub fn is_playing(&self) -> bool {
        self.core.is_audible()
    }

    pub fn playback_rate(&self) -> f64 {
        self.core.current_rate()
    }

    pub fn pitch_ratio(&self) -> f64 {
        let bits = self
            .core
            .sound
            .lock()
            .unwrap()
            .pitch
            .load(Ordering::Relaxed);
        f64::from(f32::from_bits(bits))
    }

    pub fn is_crossfading(&self) -> bool {
        crossfade::active(&self.core)
    }

    pub fn has_track(&self) -> bool {
        self.core.has_track.load(Ordering::Relaxed)
    }
}
