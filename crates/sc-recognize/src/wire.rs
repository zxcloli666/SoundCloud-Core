use std::time::Duration;

use sc_model::Track;
use serde::{Deserialize, Serialize};

use crate::model::{RecognizeMatch, RecognizeSource};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognizeRequest {
    pub attempt: u8,
    pub duration_ms: u32,
    pub locale: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shazam_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_fp: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognizeResponseStatus {
    Matched,
    Retry,
    NoMatch,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct WireExternalMeta {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub shazam_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct WireRecognizeMatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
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
    pub external: Option<WireExternalMeta>,
    #[serde(default)]
    pub candidates: Vec<Track>,
}

impl WireRecognizeMatch {
    pub fn into_match(self) -> Option<RecognizeMatch> {
        let ext = self.external.unwrap_or_default();
        let track_title = self.track.as_ref().map(|t| t.title.clone());
        let track_artist = self.track.as_ref().map(|t| t.user.username.clone());
        let track_art = self
            .track
            .as_ref()
            .and_then(|t| t.artwork_url.clone().or_else(|| t.user.avatar_url.clone()));

        let title = non_empty(self.title)
            .or_else(|| non_empty(Some(ext.title)))
            .or(track_title)
            .unwrap_or_default();
        let artist = non_empty(self.artist)
            .or_else(|| non_empty(Some(ext.artist)))
            .or(track_artist)
            .unwrap_or_default();

        if title.is_empty() && self.track.is_none() {
            return None;
        }

        Some(RecognizeMatch {
            title,
            artist,
            album: non_empty(self.album).or_else(|| non_empty(ext.album)),
            artwork_url: non_empty(self.artwork_url)
                .or_else(|| non_empty(ext.artwork_url))
                .or(track_art),
            genre: non_empty(self.genre),
            release_year: self.release_year,
            isrc: non_empty(self.isrc).or_else(|| non_empty(ext.isrc)),
            shazam_id: non_empty(self.shazam_id),
            shazam_url: non_empty(self.shazam_url).or_else(|| non_empty(ext.shazam_url)),
            offset_ms: self.offset_ms,
            confidence: self.confidence,
            source: self.source,
            track: self.track,
            candidates: self.candidates,
        })
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RecognizeResponse {
    pub status: RecognizeResponseStatus,
    #[serde(default)]
    pub retry_after_ms: Option<u32>,
    #[serde(default, rename = "match", alias = "result")]
    pub matched: Option<WireRecognizeMatch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecognizeTiming {
    pub probe_at_ms: [u32; 3],
    pub max_duration_ms: u32,
    pub level_interval: Duration,
    pub elapsed_tick: Duration,
    pub request_timeout: Duration,
}

impl Default for RecognizeTiming {
    fn default() -> Self {
        Self {
            probe_at_ms: [3_500, 6_500, 10_000],
            max_duration_ms: 12_000,
            level_interval: Duration::from_millis(35),
            elapsed_tick: Duration::from_millis(100),
            request_timeout: Duration::from_secs(10),
        }
    }
}
