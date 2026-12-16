use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

const PRESET_ORDER: [&str; 4] = ["mp3_1_0", "aac_160k", "opus_0_0", "abr_sq"];
const HYDRATION_PATTERN: &str =
    r#""hydratable"\s*:\s*"apiClient"\s*,\s*"data"\s*:\s*\{\s*"id"\s*:\s*"([^"]+)""#;

#[derive(Debug, Deserialize)]
pub(super) struct TranscodingFormat {
    pub(super) protocol: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Transcoding {
    pub(super) url: String,
    pub(super) preset: Option<String>,
    pub(super) snipped: Option<bool>,
    pub(super) format: Option<TranscodingFormat>,
}

impl Transcoding {
    pub(super) fn protocol(&self) -> Option<&str> {
        self.format.as_ref()?.protocol.as_deref()
    }

    pub(super) fn progressive(&self) -> bool {
        self.protocol() == Some("progressive")
    }

    pub(super) fn label(&self) -> &str {
        self.preset.as_deref().unwrap_or("?")
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct TrackMedia {
    pub(super) transcodings: Option<Vec<Transcoding>>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ResolvedTrack {
    pub(super) media: Option<TrackMedia>,
    pub(super) track_authorization: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Resolved {
    pub(super) url: String,
}

pub(super) struct Media {
    pub(super) transcodings: Vec<Transcoding>,
    pub(super) authorization: Option<String>,
}

impl Media {
    pub(super) fn of(track: ResolvedTrack) -> Self {
        Self {
            transcodings: track
                .media
                .and_then(|media| media.transcodings)
                .unwrap_or_default(),
            authorization: track.track_authorization,
        }
    }
}

pub(super) fn ranked_transcodings(all: &[Transcoding]) -> Vec<&Transcoding> {
    let usable: Vec<&Transcoding> = all
        .iter()
        .filter(|item| {
            let encrypted = item.protocol().unwrap_or("").contains("encrypted");
            !encrypted && !item.snipped.unwrap_or(false) && !item.url.contains("/preview")
        })
        .collect();
    let mut ordered: Vec<&Transcoding> = Vec::with_capacity(usable.len());
    for progressive in [true, false] {
        for preset in PRESET_ORDER {
            let found = usable.iter().find(|item| {
                item.progressive() == progressive && item.preset.as_deref() == Some(preset)
            });
            if let Some(item) = found {
                ordered.push(item);
            }
        }
        for item in &usable {
            let known = ordered.iter().any(|known| std::ptr::eq(*known, *item));
            if item.progressive() == progressive && !known {
                ordered.push(item);
            }
        }
    }
    ordered
}

pub(super) fn client_id_from_hydration(html: &str) -> Option<String> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(HYDRATION_PATTERN).ok());
    let captures = pattern.as_ref()?.captures(html)?;
    captures.get(1).map(|found| found.as_str().to_string())
}

pub(super) fn looks_like_resource_gone(error: &str) -> bool {
    error.contains("404")
}

pub(super) fn transcoding_target(
    transcoding_url: &str,
    client_id: &str,
    authorization: Option<&str>,
) -> String {
    let separator = if transcoding_url.contains('?') {
        "&"
    } else {
        "?"
    };
    let mut target = format!("{transcoding_url}{separator}client_id={client_id}");
    if let Some(authorization) = authorization.filter(|auth| !auth.is_empty()) {
        target.push_str("&track_authorization=");
        target.push_str(authorization);
    }
    target
}
