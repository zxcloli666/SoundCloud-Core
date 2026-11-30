use serde_json::{Map, Value, json};

use crate::legacy::defaults::empty_layout;

const ON_BY_DEFAULT: [&str; 3] = ["same_vibe", "deep_cuts", "adjacent"];
const OFF_BY_DEFAULT: [&str; 2] = ["top_artists", "fresh_drops"];
const CUSTOM_RIVER: &str = "custom";
const MERGED_SOUND_BUTTONS: [&str; 5] = ["abLoop", "sleep", "tuning", "eq", "effects"];

pub(crate) fn normalize_layouts(raw: Option<&Value>) -> Map<String, Value> {
    let mut map = match empty_layout() {
        Value::Object(map) => map,
        _ => unreachable!(),
    };
    if let Some(Value::Object(saved)) = raw {
        for (key, value) in saved {
            if value.is_array() {
                map.insert(key.clone(), value.clone());
            }
        }
    }
    map
}

pub(crate) fn deck_from_player(raw: Option<&Value>) -> Value {
    let mut layouts = normalize_layouts(raw);
    let deck_empty = layouts
        .get("deck")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty);
    let player = layouts
        .get("player")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if deck_empty && !player.is_empty() {
        let deck = player
            .into_iter()
            .filter_map(|entry| {
                let obj = entry.as_object()?;
                let id = obj.get("id")?.clone();
                let hidden = obj.get("hidden").and_then(Value::as_bool).unwrap_or(false);
                Some(json!({ "id": id, "hidden": hidden }))
            })
            .collect::<Vec<_>>();
        layouts.insert("deck".to_owned(), Value::Array(deck));
    }
    Value::Object(layouts)
}

pub(crate) fn layouts_from_river(hidden: &[String], raw: Option<&Value>) -> Value {
    let mut layouts = normalize_layouts(raw);
    if hidden.is_empty() {
        layouts.insert("stations".to_owned(), Value::Array(Vec::new()));
        return Value::Object(layouts);
    }
    if !hidden.iter().any(|item| item == "moments") {
        let home = layouts
            .get("home")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        layouts.insert("home".to_owned(), Value::Array(with_moments(home)));
    }
    layouts.insert("stations".to_owned(), Value::Array(station_entries(hidden)));
    Value::Object(layouts)
}

fn station_entries(hidden: &[String]) -> Vec<Value> {
    let has_custom = hidden.iter().any(|item| item == CUSTOM_RIVER);
    let kept_on: &[&str] = if has_custom {
        &["same_vibe", "deep_cuts", "adjacent", "discover"]
    } else {
        &[]
    };
    let all = [
        "wave",
        ON_BY_DEFAULT[0],
        ON_BY_DEFAULT[1],
        ON_BY_DEFAULT[2],
        OFF_BY_DEFAULT[0],
        OFF_BY_DEFAULT[1],
        "discover",
    ];
    all.into_iter()
        .map(|id| {
            let is_hidden =
                id != "wave" && !kept_on.contains(&id) && hidden.iter().any(|item| item == id);
            json!({ "id": id, "hidden": is_hidden })
        })
        .collect()
}

fn with_moments(mut home: Vec<Value>) -> Vec<Value> {
    let at = home
        .iter()
        .position(|entry| entry.get("id").and_then(Value::as_str) == Some("river"))
        .map_or(0, |index| index + 1);
    home.insert(at, json!({ "id": "moments", "hidden": false }));
    home
}

pub(crate) fn sound_from_buttons(raw: Option<&Value>) -> Value {
    let mut layouts = normalize_layouts(raw);
    let player = layouts
        .get("player")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let deck = layouts
        .get("deck")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    layouts.insert("player".to_owned(), Value::Array(merge_sound(player)));
    layouts.insert("deck".to_owned(), Value::Array(merge_sound(deck)));
    Value::Object(layouts)
}

fn merge_sound(saved: Vec<Value>) -> Vec<Value> {
    let shown_index = saved.iter().position(|entry| {
        let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
        let hidden = entry
            .get("hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        MERGED_SOUND_BUTTONS.contains(&id) && !hidden
    });
    let placed = saved
        .iter()
        .any(|entry| entry.get("id").and_then(Value::as_str) == Some("sound"));

    let mut out = Vec::with_capacity(saved.len());
    for (index, entry) in saved.into_iter().enumerate() {
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if shown_index == Some(index) && !placed {
            let zone = entry
                .get("zone")
                .and_then(Value::as_str)
                .unwrap_or(if id == "abLoop" { "after" } else { "right" });
            out.push(json!({ "id": "sound", "hidden": false, "zone": zone }));
            continue;
        }
        if MERGED_SOUND_BUTTONS.contains(&id.as_str()) {
            continue;
        }
        if id == "sound" && shown_index.is_some() {
            let mut obj = entry.as_object().cloned().unwrap_or_default();
            obj.insert("hidden".to_owned(), Value::Bool(false));
            out.push(Value::Object(obj));
            continue;
        }
        out.push(entry);
    }
    out
}
