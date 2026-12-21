use serde_json::{Map, Value};

use crate::normalize::normalize;
use crate::patch::to_map;
use crate::types::{EqCustomPreset, Language, Settings, TrackSort, VideoKind};

fn v27_key_to_snake(key: &str) -> String {
    match key {
        "audioCacheLimitMB" => return "audio_cache_limit_mb".to_owned(),
        "imageCacheLimitMB" => return "image_cache_limit_mb".to_owned(),
        "videoCacheLimitMB" => return "video_cache_limit_mb".to_owned(),
        _ => {}
    }
    let mut out = String::with_capacity(key.len() + 4);
    for (i, ch) in key.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn map_v27_to_core(v27: &Value) -> Settings {
    let Some(obj) = v27.as_object() else {
        return Settings::default();
    };
    let mut merged = to_map(&Settings::default());
    for (raw_key, raw) in obj {
        let key = v27_key_to_snake(raw_key);
        if !merged.contains_key(&key) {
            continue;
        }
        let Some(candidate) = prepare_field(&key, raw) else {
            continue;
        };
        let prev = merged.insert(key.clone(), candidate);
        if serde_json::from_value::<Settings>(Value::Object(merged.clone())).is_err()
            && let Some(prev) = prev
        {
            merged.insert(key, prev);
        }
    }
    let mut out: Settings = serde_json::from_value(Value::Object(merged)).unwrap_or_default();
    normalize(&mut out);
    out
}

fn prepare_field(key: &str, raw: &Value) -> Option<Value> {
    match key {
        "language" => raw
            .as_str()
            .map(|s| Value::String(Language::parse_lossy(s).code().to_owned())),
        "video_order" | "video_off" => {
            let items = raw
                .as_array()?
                .iter()
                .filter(|item| serde_json::from_value::<VideoKind>((*item).clone()).is_ok())
                .cloned()
                .collect();
            Some(Value::Array(items))
        }
        "eq_custom_presets" => {
            let items = raw
                .as_array()?
                .iter()
                .filter(|item| serde_json::from_value::<EqCustomPreset>((*item).clone()).is_ok())
                .cloned()
                .collect();
            Some(Value::Array(items))
        }
        "playlist_sorts" => {
            let mut out = Map::new();
            for (urn, value) in raw.as_object()? {
                if serde_json::from_value::<TrackSort>(value.clone()).is_ok() {
                    out.insert(urn.clone(), value.clone());
                }
            }
            Some(Value::Object(out))
        }
        _ => Some(raw.clone()),
    }
}
