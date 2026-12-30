use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use percent_encoding::percent_decode_str;
use serde_json::Value;

use super::{ExtList, ExtTrack};

const EMBED_PLAYLIST_CAP: usize = 100;
const NBSP: char = '\u{a0}';

fn script_bodies(html: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    let mut rest = html;
    while let Some(open) = rest.find("<script") {
        let after = &rest[open..];
        let Some(start) = after.find('>') else { break };
        let Some(end) = after.find("</script>") else {
            break;
        };
        if end > start {
            bodies.push(after[start + 1..end].trim());
        }
        rest = &after[end + "</script>".len()..];
    }
    bodies
}

fn decode_base64_json(body: &str) -> Option<Value> {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return None;
    }
    STANDARD
        .decode(&compact)
        .or_else(|_| STANDARD_NO_PAD.decode(&compact))
        .or_else(|_| URL_SAFE.decode(&compact))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&compact))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn parse_script(body: &str) -> Option<Value> {
    if let Ok(value) = serde_json::from_str(body) {
        return Some(value);
    }
    if let Some(value) = decode_base64_json(body) {
        return Some(value);
    }
    if body.contains('%')
        && let Ok(decoded) = percent_decode_str(body).decode_utf8()
    {
        return serde_json::from_str(&decoded)
            .ok()
            .or_else(|| decode_base64_json(&decoded));
    }
    None
}

fn find_key<'a>(value: &'a Value, key: &str, depth: usize) -> Option<&'a Value> {
    if depth > 14 {
        return None;
    }
    match value {
        Value::Object(map) if map.get(key).is_some_and(Value::is_array) => Some(value),
        Value::Object(map) => map
            .values()
            .find_map(|inner| find_key(inner, key, depth + 1)),
        Value::Array(list) => list
            .iter()
            .find_map(|inner| find_key(inner, key, depth + 1)),
        _ => None,
    }
}

pub(super) fn find_entity(html: &str) -> Option<Value> {
    let roots: Vec<Value> = script_bodies(html)
        .into_iter()
        .filter_map(parse_script)
        .collect();
    let known = [
        "/props/pageProps/state/data/entity",
        "/state/data/entity",
        "/data/entity",
    ];
    for root in &roots {
        if let Some(entity) = known.iter().find_map(|pointer| root.pointer(pointer)) {
            return Some(entity.clone());
        }
    }
    roots
        .iter()
        .find_map(|root| find_key(root, "trackList", 0))
        .cloned()
}

fn artists_of(value: &Value) -> String {
    let named: Vec<&str> = value["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| artist.as_str().or_else(|| artist["name"].as_str()))
        .collect();
    let joined = if named.is_empty() {
        value["subtitle"].as_str().unwrap_or("").to_string()
    } else {
        named.join(", ")
    };
    joined.replace(NBSP, " ").trim().to_string()
}

fn title_of(value: &Value) -> Option<&str> {
    value["title"]
        .as_str()
        .or_else(|| value["name"].as_str())
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

fn duration_of(value: &Value) -> Option<u64> {
    value["duration"]
        .as_u64()
        .or_else(|| value["duration_ms"].as_u64())
        .or_else(|| value["durationMs"].as_u64())
        .filter(|ms| *ms > 0)
}

fn to_track(value: &Value) -> Option<ExtTrack> {
    Some(ExtTrack {
        artist: artists_of(value),
        title: title_of(value)?.to_string(),
        duration_ms: duration_of(value),
    })
}

pub(super) fn read_entity(entity: &Value, kind: &str) -> ExtList {
    let title = title_of(entity).unwrap_or("").to_string();
    let listed = entity["trackList"]
        .as_array()
        .or_else(|| entity.pointer("/tracks/items").and_then(Value::as_array));
    let tracks: Vec<ExtTrack> = match listed {
        Some(list) if !list.is_empty() => list
            .iter()
            .filter_map(|item| item.get("track").or(Some(item)).and_then(to_track))
            .collect(),
        _ => to_track(entity).into_iter().collect(),
    };
    let partial = kind == "playlist" && tracks.len() >= EMBED_PLAYLIST_CAP;
    ExtList {
        title,
        tracks,
        partial,
    }
}
