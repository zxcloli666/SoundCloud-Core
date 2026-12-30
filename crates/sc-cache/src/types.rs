use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::meta::{DownloadSource, Metadata, PlaybackQuality};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TrackCacheEntry {
    pub path: String,
    pub quality: Option<PlaybackQuality>,
    pub source: Option<DownloadSource>,
    pub accepted_short: bool,
    pub pinned: bool,
}

impl TrackCacheEntry {
    pub(crate) fn of(path: &std::path::Path, meta: Option<&Metadata>, pinned: bool) -> Self {
        let accepted_short = meta.is_some_and(|meta| {
            meta.duration_ms.is_some() && meta.duration_ms == meta.expected_duration_ms
        });
        Self {
            path: path.to_string_lossy().into_owned(),
            quality: meta.map(|meta| meta.quality),
            source: meta.and_then(|meta| meta.source),
            accepted_short,
            pinned,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum Stage {
    Clean,
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CacheInventoryEntry {
    pub urn: String,
    #[ts(type = "number")]
    pub bytes: u64,
    pub stage: Stage,
    pub liked: bool,
    pub quality: Option<PlaybackQuality>,
    pub source: Option<DownloadSource>,
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
    #[ts(type = "number | null")]
    pub expected_duration_ms: Option<u64>,
    #[ts(type = "number | null")]
    pub modified_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum TranscoderState {
    Ready,
    Preparing,
    #[default]
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TranscodeStatus {
    pub ffmpeg: TranscoderState,
    pub incoming: u32,
    #[ts(type = "number")]
    pub incoming_bytes: u64,
    pub transcoding: u32,
    pub transcoding_urns: Vec<String>,
    pub clean: u32,
    #[ts(type = "number")]
    pub clean_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum ExportFormat {
    M4a,
    Mp3,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
pub struct ExportEffects {
    pub rate: f64,
    pub pitch: f64,
}

impl Default for ExportEffects {
    fn default() -> Self {
        Self {
            rate: 1.0,
            pitch: 0.0,
        }
    }
}

impl ExportEffects {
    pub fn normalized(self) -> Option<Self> {
        let rate = if self.rate.is_finite() {
            self.rate.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let pitch = if self.pitch.is_finite() {
            self.pitch.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let active = (rate - 1.0).abs() > 0.001 || pitch.abs() > 0.01;
        active.then_some(Self { rate, pitch })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
pub struct ExportTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub track: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub cover_url: Option<String>,
    pub format: ExportFormat,
    pub tags: ExportTags,
    pub effects: Option<ExportEffects>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ExportOutcome {
    pub path: String,
    pub skipped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct DownloadProgress {
    #[ts(type = "number")]
    pub downloaded: u64,
    #[ts(type = "number")]
    pub total: u64,
    pub progress: f64,
    pub source: Option<DownloadSource>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Saved {
    pub urns: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum BulkPhase {
    Start,
    Progress,
    Done,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct BulkStatus {
    pub scope: String,
    pub total: u32,
    pub done: u32,
    pub failed: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct BulkProgress {
    pub phase: BulkPhase,
    pub scope: String,
    pub total: u32,
    pub done: u32,
    pub failed: u32,
    pub skipped: u32,
}

impl BulkProgress {
    pub(crate) fn of(phase: BulkPhase, status: &BulkStatus) -> Self {
        Self {
            phase,
            scope: status.scope.clone(),
            total: status.total,
            done: status.done,
            failed: status.failed,
            skipped: status.skipped,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct BulkView {
    pub active: Option<BulkProgress>,
    pub finished: Option<BulkProgress>,
}
