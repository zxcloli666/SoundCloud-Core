use sc_player::{AbLoop, Player, PlayerNow};
use sc_sound::Speed;
use serde::Deserialize;

pub(crate) fn speed_of(now: &PlayerNow) -> Speed {
    Speed {
        rate: now.rate,
        pitch: now.pitch,
        pitch_mode: now.pitch_mode,
    }
}

pub(crate) fn apply_speed(speed: Speed, player: &Player) {
    player.set_speed(speed.rate, speed.pitch, speed.pitch_mode);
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
            speed: speed_of(now),
            ab_loop: now.ab_loop,
        }
    }
}
