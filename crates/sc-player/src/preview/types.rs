use sc_cache::Ask;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const PREVIEW_KEY: &str = "player.preview";
pub const PREVIEW_ENDED_EVENT: &str = "player.preview_ended";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PlayerPreviewKind {
    Hover,
    Moment,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PlayerPreviewPhase {
    #[default]
    Idle,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerPreview {
    pub urn: Option<String>,
    pub kind: Option<PlayerPreviewKind>,
    pub phase: PlayerPreviewPhase,
    #[ts(type = "number")]
    pub pos: u64,
    #[ts(type = "number")]
    pub at: u64,
    #[ts(type = "number | null")]
    pub end_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerPreviewEnded {
    pub urn: String,
    pub kind: PlayerPreviewKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerPreviewPlay {
    pub urn: String,
    pub kind: PlayerPreviewKind,
    #[serde(default)]
    #[ts(type = "number | undefined")]
    pub start_ms: u64,
    #[serde(default)]
    #[ts(type = "number | null | undefined")]
    pub end_ms: Option<u64>,
    #[serde(default)]
    #[ts(type = "number | null | undefined")]
    pub fade_in_ms: Option<u64>,
    #[serde(default)]
    #[ts(type = "number | undefined")]
    pub crossfade_ms: u64,
    #[serde(default, flatten)]
    #[ts(flatten)]
    pub ask: Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerPreviewStarted {
    #[ts(type = "number")]
    pub start_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default, deny_unknown_fields)]
pub struct PlayerPreviewStop {
    #[ts(type = "number | undefined")]
    pub fade_ms: u64,
    pub kind: Option<PlayerPreviewKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPreviewPause {
    pub paused: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PlayerPreviewVolume {
    pub volume: f64,
}
