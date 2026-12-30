use serde_json::Value;

use crate::types::SpotifyPlaylistInfo;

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

pub(super) fn to_track(track: &Value) -> Option<ExtTrack> {
    let title = track["name"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist = track["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| artist["name"].as_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    Some(ExtTrack {
        artist,
        title: title.to_string(),
        duration_ms: track["duration_ms"].as_u64().filter(|ms| *ms > 0),
    })
}

pub(super) fn wrapped_track(entry: &Value) -> Option<ExtTrack> {
    let inner = entry.get("track").or_else(|| entry.get("item"))?;
    (!inner.is_null()).then(|| to_track(inner)).flatten()
}

pub(super) fn has_next(page: &Value) -> bool {
    page["next"].as_str().is_some_and(|next| !next.is_empty())
}

pub(super) fn total_of(page: &Value) -> usize {
    page["total"].as_u64().unwrap_or(0) as usize
}

pub(super) fn items_of(page: &Value) -> &[Value] {
    page["items"].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn playlist_info(item: &Value) -> Option<SpotifyPlaylistInfo> {
    let id = item["id"].as_str()?.trim();
    let title = item["name"].as_str()?.trim();
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let track_count = item
        .pointer("/tracks/total")
        .or_else(|| item.pointer("/items/total"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let artwork_url = item
        .pointer("/images/0/url")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(SpotifyPlaylistInfo {
        id: id.to_string(),
        title: title.to_string(),
        track_count,
        artwork_url,
    })
}
