use serde_json::{Map, Value};

use crate::normalize::normalize;
use crate::patch::to_map;
use crate::types::{EqCustomPreset, Language, Settings, TrackSort, VideoKind};

pub(crate) fn map_v27_to_core(v27: &Value) -> Settings {
    let Some(obj) = v27.as_object() else {
        return Settings::default();
    };
    let mut merged = to_map(&Settings::default());
    for (key, raw) in obj {
        if !merged.contains_key(key) {
            continue;
        }
        let Some(candidate) = prepare_field(key, raw) else {
            continue;
        };
        let prev = merged.insert(key.clone(), candidate);
        if serde_json::from_value::<Settings>(Value::Object(merged.clone())).is_err()
            && let Some(prev) = prev
        {
            merged.insert(key.clone(), prev);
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
        "videoOrder" | "videoOff" => {
            let items = raw
                .as_array()?
                .iter()
                .filter(|item| serde_json::from_value::<VideoKind>((*item).clone()).is_ok())
                .cloned()
                .collect();
            Some(Value::Array(items))
        }
        "eqCustomPresets" => {
            let items = raw
                .as_array()?
                .iter()
                .filter(|item| serde_json::from_value::<EqCustomPreset>((*item).clone()).is_ok())
                .cloned()
                .collect();
            Some(Value::Array(items))
        }
        "playlistSorts" => {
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
