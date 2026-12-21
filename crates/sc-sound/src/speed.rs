use sc_player::{AbLoop, PitchMode, Player, PlayerNow, clamp_pitch, clamp_rate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Speed {
    pub rate: f64,
    pub pitch: f64,
    #[serde(alias = "pitchMode")]
    pub pitch_mode: PitchMode,
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            rate: 1.0,
            pitch: 0.0,
            pitch_mode: PitchMode::Auto,
        }
    }
}

impl Speed {
    pub(crate) fn of(now: &PlayerNow) -> Self {
        Self {
            rate: now.rate,
            pitch: now.pitch,
            pitch_mode: now.pitch_mode,
        }
    }

    pub(crate) fn clamped(self) -> Self {
        Self {
            rate: clamp_rate(self.rate),
            pitch: clamp_pitch(self.pitch),
            ..self
        }
    }

    pub(crate) fn apply(self, player: &Player) {
        player.set_speed(self.rate, self.pitch, self.pitch_mode);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct Live {
    pub track: Option<String>,
    #[serde(flatten)]
    pub speed: Speed,
    #[serde(alias = "abLoop")]
    pub ab_loop: Option<AbLoop>,
}

impl Live {
    pub(crate) fn of(now: &PlayerNow) -> Self {
        Self {
            track: now.track.clone(),
            speed: Speed::of(now),
            ab_loop: now.ab_loop,
        }
    }
}
