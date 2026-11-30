use std::collections::HashSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::eq::{EQ_CUSTOM_PRESET_LIMIT, clean_preset_name, is_valid_preset_id};
use crate::normalize::normalize;
use crate::types::Settings;

#[derive(Debug, Default, Clone, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "Partial<Settings>")]
pub(crate) struct SettingsPatch(pub Map<String, Value>);

#[derive(Debug, Default, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetArgs {
    #[serde(default)]
    #[ts(optional, type = "Array<keyof Settings>")]
    pub keys: Option<Vec<String>>,
}

pub fn to_map<T: Serialize>(value: &T) -> Map<String, Value> {
    match serde_json::to_value(value).expect("value serializes to json") {
        Value::Object(map) => map,
        _ => panic!("value does not serialize to a json object"),
    }
}

pub fn merge_patch<T>(current: &T, patch: &Map<String, Value>) -> Result<T, String>
where
    T: Serialize + DeserializeOwned,
{
    let mut merged = to_map(current);
    for key in patch.keys() {
        if !merged.contains_key(key) {
            return Err(format!("unknown setting {key}"));
        }
    }
    for (key, value) in patch {
        merged.insert(key.clone(), value.clone());
    }
    serde_json::from_value(Value::Object(merged)).map_err(|err| err.to_string())
}

pub fn reset_keys<T>(current: &T, keys: &[String]) -> Result<T, String>
where
    T: Serialize + DeserializeOwned + Default,
{
    let defaults = to_map(&T::default());
    let mut merged = to_map(current);
    for key in keys {
        let Some(default_val) = defaults.get(key) else {
            return Err(format!("unknown setting {key}"));
        };
        merged.insert(key.clone(), default_val.clone());
    }
    serde_json::from_value(Value::Object(merged)).map_err(|err| err.to_string())
}

pub(crate) fn apply_patch(
    settings: &mut Settings,
    patch: Map<String, Value>,
) -> Result<(), String> {
    let mut next = merge_patch(settings, &patch)?;

    if patch.contains_key("eqCustomPresets") {
        validate_custom_presets(&next.eq_custom_presets)?;
    }
    if patch.contains_key("playlistSorts")
        && next.playlist_sorts.keys().any(|urn| urn.trim().is_empty())
    {
        return Err("playlist sort urn must not be empty".to_owned());
    }
    if patch.contains_key("eqGains") && !patch.contains_key("eqPreset") {
        next.eq_preset = "custom".to_owned();
    }
    if patch.contains_key("videoEnabled") && !patch.contains_key("videoUserSet") {
        next.video_user_set = true;
    }
    if patch.contains_key("eqPreset")
        && !is_valid_preset_id(&next.eq_preset, &next.eq_custom_presets)
    {
        return Err(format!("unknown eqPreset {}", next.eq_preset));
    }

    normalize(&mut next);
    *settings = next;
    Ok(())
}

pub(crate) fn apply_reset(settings: &mut Settings, keys: Option<&[String]>) -> Result<(), String> {
    let Some(keys) = keys else {
        *settings = Settings::default();
        return Ok(());
    };
    let mut next = reset_keys(settings, keys)?;
    normalize(&mut next);
    *settings = next;
    Ok(())
}

fn validate_custom_presets(presets: &[crate::types::EqCustomPreset]) -> Result<(), String> {
    if presets.len() > EQ_CUSTOM_PRESET_LIMIT {
        return Err(format!(
            "eqCustomPresets exceeds limit of {EQ_CUSTOM_PRESET_LIMIT}"
        ));
    }
    let mut seen_ids = HashSet::with_capacity(presets.len());
    for item in presets {
        let id = item.id.trim();
        if id.is_empty() {
            return Err("custom preset id must not be empty".to_owned());
        }
        if !seen_ids.insert(id.to_owned()) {
            return Err(format!("duplicate custom preset id {id}"));
        }
        if clean_preset_name(&item.name).is_empty() {
            return Err("custom preset name must not be empty".to_owned());
        }
    }
    Ok(())
}
