mod defaults;
mod layouts;
mod map;

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Map, Value};

use crate::legacy::defaults::v27_defaults;
use crate::legacy::layouts::{deck_from_player, layouts_from_river, sound_from_buttons};
use crate::limits::{normalize_audio_cache_limit, normalize_image_cache_limit};
use crate::types::{Language, Settings};

const LEGACY_VERSION: u32 = 27;

pub fn load_v27(path: &Path) -> Option<Value> {
    let bytes = read_legacy(path)?;
    load_v27_bytes(&bytes)
}

pub(crate) fn load_v27_bytes(bytes: &[u8]) -> Option<Value> {
    let doc = parse_legacy(bytes)?;
    Some(migrate_to_v27(doc.state, doc.version))
}

pub(crate) fn import_core(path: &Path, default_language: Language) -> Option<Settings> {
    let bytes = read_legacy(path)?;
    let doc = parse_legacy(&bytes)?;
    let has_language = doc
        .state
        .as_object()
        .and_then(|obj| obj.get("language"))
        .and_then(Value::as_str)
        .is_some_and(|raw| !raw.trim().is_empty());
    let v27 = migrate_to_v27(doc.state, doc.version);
    let mut settings = map::map_v27_to_core(&v27);
    if !has_language {
        settings.language = default_language;
    }
    Some(settings)
}

fn read_legacy(path: &Path) -> Option<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            tracing::warn!(path = %path.display(), %err, "failed to read legacy settings file");
            None
        }
    }
}

fn parse_legacy(bytes: &[u8]) -> Option<sc_store::legacy::ZustandDoc> {
    let doc = match sc_store::legacy::parse_zustand(bytes) {
        Ok(doc) => doc,
        Err(err) => {
            tracing::warn!(%err, "failed to parse legacy zustand settings");
            return None;
        }
    };
    if doc.version > LEGACY_VERSION {
        tracing::warn!(
            version = doc.version,
            supported = LEGACY_VERSION,
            "legacy settings version is newer than supported"
        );
        return None;
    }
    Some(doc)
}

pub(crate) fn migrate_to_v27(persisted_state: Value, version: u32) -> Value {
    let prev = match persisted_state {
        Value::Object(map) => map,
        _ => Map::new(),
    };

    let high_quality_streaming = prev
        .get("highQualityStreaming")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let river_hidden = prev
        .get("riverHidden")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut next = v27_defaults();
    for (key, value) in &prev {
        if matches!(
            key.as_str(),
            "highQualityStreaming" | "riverHidden" | "soundwaveDiversity"
        ) {
            continue;
        }
        next.insert(key.clone(), value.clone());
    }

    if version < LEGACY_VERSION {
        let inferred_mode = match prev.get("soundwaveDiversity").and_then(Value::as_f64) {
            Some(diversity) if diversity > 0.5 => "diverse",
            _ => "similar",
        };
        let soundwave_mode = match prev.get("soundwaveMode") {
            Some(value) if !value.is_null() => value.clone(),
            _ => Value::String(inferred_mode.to_owned()),
        };
        next.insert("soundwaveMode".to_owned(), soundwave_mode);
    }

    if version < 20 {
        let audio_limit = next
            .get("audioCacheLimitMB")
            .and_then(Value::as_f64)
            .map(normalize_audio_cache_limit)
            .unwrap_or(1024);
        let image_limit = next
            .get("imageCacheLimitMB")
            .and_then(Value::as_f64)
            .map(normalize_image_cache_limit)
            .unwrap_or(1024);
        let video_limit = next
            .get("videoCacheLimitMB")
            .and_then(Value::as_f64)
            .map(normalize_image_cache_limit)
            .unwrap_or(1024);
        next.insert("audioCacheLimitMB".to_owned(), Value::from(audio_limit));
        next.insert("imageCacheLimitMB".to_owned(), Value::from(image_limit));
        next.insert("videoCacheLimitMB".to_owned(), Value::from(video_limit));
    }

    if version < 21 {
        let quality = match prev.get("streamQuality") {
            Some(value) if !value.is_null() => value.clone(),
            _ => Value::String(if high_quality_streaming { "hq" } else { "auto" }.to_owned()),
        };
        next.insert("streamQuality".to_owned(), quality);
    }

    if version < 23 {
        let send_reports = match prev.get("sendErrorReports") {
            Some(value) if !value.is_null() => value.clone(),
            _ => Value::Bool(true),
        };
        next.insert("sendErrorReports".to_owned(), send_reports);
    }

    if version < 24 {
        let hover_preview = match prev.get("hoverPreviewDuringPlayback") {
            Some(value) if !value.is_null() => value.clone(),
            _ => Value::Bool(false),
        };
        next.insert("hoverPreviewDuringPlayback".to_owned(), hover_preview);
    }

    if version < 25 {
        let layouts = deck_from_player(next.get("layouts"));
        next.insert("layouts".to_owned(), layouts);
    }

    if version < 26 {
        let layouts = layouts_from_river(&river_hidden, next.get("layouts"));
        next.insert("layouts".to_owned(), layouts);
    }

    if version < 27 {
        let layouts = sound_from_buttons(next.get("layouts"));
        next.insert("layouts".to_owned(), layouts);
    }

    Value::Object(next)
}
