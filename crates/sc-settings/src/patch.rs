use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::normalize::normalize;
use crate::types::Settings;
use crate::wave::normalize_versions;

const SOUND_KEYS: [&str; 5] = [
    "eq_enabled",
    "eq_gains",
    "eq_preset",
    "eq_preamp",
    "eq_custom_presets",
];

#[derive(Debug, Default, Clone, Deserialize, TS)]
#[serde(transparent)]
#[ts(
    type = "Partial<Omit<Settings, \"eq_enabled\" | \"eq_gains\" | \"eq_preset\" | \"eq_preamp\" | \"eq_custom_presets\">>"
)]
pub(crate) struct SettingsPatch(pub Map<String, Value>);

#[derive(Debug, Default, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetArgs {
    #[serde(default)]
    #[ts(
        optional,
        type = "Array<Exclude<keyof Settings, \"eq_enabled\" | \"eq_gains\" | \"eq_preset\" | \"eq_preamp\" | \"eq_custom_presets\">>"
    )]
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
    refuse_sound_keys(patch.keys())?;
    let mut next = merge_patch(settings, &patch)?;
    if patch.contains_key("playlist_sorts")
        && next.playlist_sorts.keys().any(|urn| urn.trim().is_empty())
    {
        return Err("playlist sort urn must not be empty".to_owned());
    }
    if patch.contains_key("video_enabled") && !patch.contains_key("video_user_set") {
        next.video_user_set = true;
    }
    if patch.contains_key("soundwave_versions") {
        next.soundwave_versions = normalize_versions(&next.soundwave_versions).to_owned();
        next.soundwave_no_remixes = next.soundwave_versions != "all";
    } else if patch.contains_key("soundwave_no_remixes") {
        next.soundwave_versions = if next.soundwave_no_remixes {
            "no_remixes".to_owned()
        } else {
            "all".to_owned()
        };
    }
    normalize(&mut next);
    *settings = next;
    Ok(())
}

pub(crate) fn apply_reset(settings: &mut Settings, keys: Option<&[String]>) -> Result<(), String> {
    let Some(keys) = keys else {
        let kept = std::mem::take(settings);
        *settings = Settings {
            eq_enabled: kept.eq_enabled,
            eq_gains: kept.eq_gains,
            eq_preset: kept.eq_preset,
            eq_preamp: kept.eq_preamp,
            eq_custom_presets: kept.eq_custom_presets,
            ..Settings::default()
        };
        return Ok(());
    };
    refuse_sound_keys(keys)?;
    let mut next = reset_keys(settings, keys)?;
    let resets_versions = keys.iter().any(|k| k == "soundwave_versions");
    let resets_no_remixes = keys.iter().any(|k| k == "soundwave_no_remixes");
    if resets_versions && !resets_no_remixes {
        next.soundwave_no_remixes = next.soundwave_versions != "all";
    } else if resets_no_remixes && !resets_versions {
        next.soundwave_versions = if next.soundwave_no_remixes {
            "no_remixes".to_owned()
        } else {
            "all".to_owned()
        };
    }
    normalize(&mut next);
    *settings = next;
    Ok(())
}

fn refuse_sound_keys<'a>(keys: impl IntoIterator<Item = &'a String>) -> Result<(), String> {
    match keys
        .into_iter()
        .find(|key| SOUND_KEYS.contains(&key.as_str()))
    {
        Some(key) => Err(format!(
            "{key} belongs to the sound: change it with the sound.* methods"
        )),
        None => Ok(()),
    }
}
