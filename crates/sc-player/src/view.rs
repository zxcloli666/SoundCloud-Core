use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;

use crate::state::State;
use crate::types::{
    AbLoop, PitchMode, PlaybackQuality, PlaybackSource, QueueContext, QueueOrigin, RepeatMode,
    SleepKind,
};

pub const NOW_KEY: &str = "player.now";
pub const QUEUE_KEY: &str = "player.queue";
pub const CLOCK_KEY: &str = "player.clock";
pub const SLEEP_KEY: &str = "player.sleep";

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerNow {
    pub track: Option<String>,
    pub playing: bool,
    pub volume: u32,
    pub muted_volume: u32,
    pub rate: f64,
    pub pitch: f64,
    pub pitch_mode: PitchMode,
    pub pitch_effective: f64,
    pub ab_loop: Option<AbLoop>,
    pub quality: Option<PlaybackQuality>,
    pub source: Option<PlaybackSource>,
    pub play_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerQueue {
    pub tracks: Vec<String>,
    pub index: Option<usize>,
    pub detached: bool,
    pub origins: BTreeMap<String, QueueOrigin>,
    pub context: Option<QueueContext>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub play_next: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerClock {
    pub pos: f64,
    pub at: u64,
    pub rate: f64,
    pub playing: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerSleep {
    pub kind: Option<SleepKind>,
    pub ends_at: Option<u64>,
}

impl PlayerNow {
    pub(crate) fn of(state: &State) -> Self {
        Self {
            track: state.current_urn().map(str::to_owned),
            playing: state.playing,
            volume: state.volume,
            muted_volume: state.volume_before_mute,
            rate: state.rate,
            pitch: state.pitch,
            pitch_mode: state.pitch_mode,
            pitch_effective: state.pitch_effective(),
            ab_loop: state.ab_loop,
            quality: state.quality,
            source: state.source,
            play_seq: state.play_seq,
        }
    }
}

impl PlayerQueue {
    pub(crate) fn of(state: &State) -> Self {
        let queue = &state.queue;
        Self {
            tracks: queue.tracks.iter().map(|track| track.urn.clone()).collect(),
            index: queue.index,
            detached: queue.detached,
            origins: queue
                .origins
                .iter()
                .map(|(urn, origin)| (urn.clone(), *origin))
                .collect(),
            context: queue.context.clone(),
            shuffle: queue.shuffle,
            repeat: queue.repeat,
            play_next: queue.queued_next(),
        }
    }
}

impl PlayerClock {
    pub(crate) fn of(state: &State) -> Self {
        Self {
            pos: state.clock.pos,
            at: state.clock.at,
            rate: state.clock_rate(),
            playing: state.playing && state.clock.running,
        }
    }
}
