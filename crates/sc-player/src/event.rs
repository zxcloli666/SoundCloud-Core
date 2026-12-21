use std::sync::Arc;

use sc_model::Track;
use serde::Serialize;
use ts_rs::TS;

use crate::types::AbLoop;

pub const ENDED_EVENT: &str = "player.queue_ended";
pub const SKIPPED_EVENT: &str = "player.skipped";

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    Track(TrackStart),
    Playing(bool),
    Seek(f64),
    Align(f64),
    Volume(u32),
    Fade(f64),
    Speed { rate: f64, pitch: f64 },
    Nudge(f64),
    AbLoop(Option<AbLoop>),
    DropCopy,
    Replay,
    Clear,
    Ended(EndReason),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackStart {
    pub track: Arc<Track>,
    pub play_seq: u64,
    pub start: f64,
    pub playing: bool,
    pub fresh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Stopped,
    AutoplayOff,
    Local,
    NoContinuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    Disliked,
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct QueueEnded {
    pub reason: EndReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TrackSkipped {
    pub urn: String,
    pub title: String,
    pub reason: SkipReason,
}
