use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::{AbBound, PitchMode, QueueContext, QueueOrigin, RepeatMode};

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPlay {
    pub track: Track,
    #[serde(default)]
    #[ts(optional)]
    pub queue: Option<Vec<Track>>,
    #[serde(default)]
    #[ts(optional)]
    pub context: Option<QueueContext>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPlayAt {
    pub track: Track,
    pub at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerIndex {
    pub index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerSeek {
    pub pos: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerVolume {
    pub volume: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerRate {
    pub rate: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPitch {
    pub semitones: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPitchMode {
    pub mode: PitchMode,
}

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerSleepStart {
    pub minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerTracks {
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerAdd {
    pub tracks: Vec<Track>,
    #[serde(default)]
    #[ts(optional)]
    pub origin: Option<QueueOrigin>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerOrigin {
    pub urn: String,
    pub origin: Option<QueueOrigin>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerMove {
    pub from: usize,
    pub to: usize,
    #[serde(default)]
    #[ts(optional)]
    pub moved: Option<PlayerOrigin>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerContext {
    pub context: Option<QueueContext>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerShuffle {
    pub on: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerRepeat {
    pub mode: RepeatMode,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerAbCycle {
    #[serde(default)]
    #[ts(optional)]
    pub pos: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerAbNudge {
    pub bound: AbBound,
    pub value: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerTrack {
    pub track: Track,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerTrimSet {
    #[serde(default)]
    #[ts(optional)]
    pub urn: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub start_ms: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub end_ms: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerTrimClear {
    #[serde(default)]
    #[ts(optional)]
    pub urn: Option<String>,
}
