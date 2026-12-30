use serde_json::Value;

use crate::failure::{Failure, ImportFailureCode};
use crate::types::VkPlaylistInfo;

use super::ExtTrack;

pub fn clean_token(raw: &str) -> String {
    let raw = raw.trim().trim_matches('"').trim();
    if let Some((_, rest)) = raw.split_once("access_token=") {
        return rest
            .split(['&', '#', ' '])
            .next()
            .unwrap_or(rest)
            .trim()
            .to_string();
    }
    let lowered = raw.to_ascii_lowercase();
    if lowered == "bearer" {
        return String::new();
    }
    if lowered.starts_with("bearer ") || lowered.starts_with("bearer\t") {
        return raw[6..].trim().to_string();
    }
    raw.to_string()
}

pub(super) fn is_auth_error(code: i64) -> bool {
    matches!(code, 5 | 27 | 28 | 1105 | 1114 | 1116 | 1117)
}

pub(super) fn is_access_denied(code: i64) -> bool {
    matches!(code, 15 | 30 | 201 | 203)
}

fn is_retryable_error(code: i64) -> bool {
    matches!(code, 6 | 9 | 10)
}

pub(super) fn map_vk_error(error: &Value) -> (Failure, bool) {
    let code = error["error_code"].as_i64().unwrap_or(0);
    if is_auth_error(code) {
        return (
            Failure::token_invalid(401, format!("vk auth failed (code {code})")),
            false,
        );
    }
    if is_access_denied(code) {
        return (
            Failure::new(
                ImportFailureCode::SourceNotFound,
                format!("vk access denied (code {code})"),
            ),
            false,
        );
    }
    let failure = Failure::unavailable(format!("vk api error (code {code})"));
    (failure, is_retryable_error(code))
}

pub(super) fn to_track(item: &Value) -> Option<ExtTrack> {
    let artist = item["artist"].as_str().unwrap_or("").trim();
    let base_title = item["title"].as_str().unwrap_or("").trim();
    let subtitle = item["subtitle"].as_str().unwrap_or("").trim();
    if artist.is_empty() && base_title.is_empty() {
        return None;
    }
    let title =
        if !subtitle.is_empty() && !base_title.to_lowercase().contains(&subtitle.to_lowercase()) {
            format!("{base_title} ({subtitle})")
        } else {
            base_title.to_string()
        };
    let duration_ms = item["duration"]
        .as_u64()
        .filter(|secs| *secs > 0)
        .and_then(|secs| secs.checked_mul(1000));
    Some(ExtTrack {
        artist: artist.to_string(),
        title,
        duration_ms,
    })
}

pub(super) fn to_playlist(item: &Value) -> Option<VkPlaylistInfo> {
    let id = item["id"].as_i64()?;
    let owner_id = item["owner_id"].as_i64()?;
    let title = item["title"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let track_count = item["count"].as_u64().unwrap_or(0) as usize;
    let access_key = item["access_key"]
        .as_str()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string);
    let artwork_url = item
        .pointer("/photo/photo_300")
        .or_else(|| item.pointer("/thumbs/0/photo_300"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(VkPlaylistInfo {
        id,
        owner_id,
        title: title.to_string(),
        track_count,
        access_key,
        artwork_url,
    })
}
