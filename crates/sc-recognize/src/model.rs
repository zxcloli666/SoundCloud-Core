use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ports::{CaptureCaps, CaptureSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum RecognizePhase {
    #[default]
    Idle,
    Listening,
    Matching,
    Matched,
    NoMatch,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum RecognizeSource {
    #[default]
    Local,
    Shazam,
    Hybrid,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct RecognizeMatch {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub release_year: Option<u32>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub shazam_id: Option<String>,
    #[serde(default)]
    pub shazam_url: Option<String>,
    #[serde(default)]
    pub offset_ms: Option<i32>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub source: RecognizeSource,
    #[serde(default)]
    pub track: Option<Track>,
    #[serde(default)]
    pub candidates: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct RecognizeState {
    pub phase: RecognizePhase,
    pub source: CaptureSource,
    pub elapsed_ms: u32,
    pub attempt: u8,
    pub caps: CaptureCaps,
    pub result: Option<RecognizeMatch>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

impl RecognizeState {
    pub fn idle(caps: CaptureCaps) -> Self {
        Self {
            phase: RecognizePhase::Idle,
            source: CaptureSource::System,
            elapsed_ms: 0,
            attempt: 0,
            caps,
            result: None,
            error_code: None,
            error_message: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeHistoryItem {
    pub id: String,
    #[ts(type = "number")]
    pub recognized_at_ms: i64,
    pub capture_source: CaptureSource,
    pub result: RecognizeMatch,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeHistory {
    #[serde(default)]
    pub items: Vec<RecognizeHistoryItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum RecognizeNoticeKind {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeNotice {
    pub kind: RecognizeNoticeKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeStartArgs {
    pub source: CaptureSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeHistoryRemoveArgs {
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeOpenSettingsArgs {
    pub source: CaptureSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RecognizeFileArgs {
    pub path: String,
}
