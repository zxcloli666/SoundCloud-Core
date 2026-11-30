use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use sc_model::Track;
use sc_store::legacy::parse_zustand;
use serde::Deserialize;
use serde_json::Value;

use crate::sound::{clamp_pitch, clamp_rate, clamp_volume, ear_volume};
use crate::stored::Stored;
use crate::types::{PitchMode, QueueContext, QueueOrigin, RepeatMode};

const FILE: &str = "sc-player.json";
const VERSION: u32 = 4;
const EAR_VERSION: u32 = 3;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Old {
    volume: Option<f64>,
    volume_before_mute: Option<f64>,
    ear_volume: Option<f64>,
    ear_volume_before_mute: Option<f64>,
    current_track: Option<Value>,
    queue: Vec<Value>,
    queue_origins: BTreeMap<String, Value>,
    queue_context: Option<Value>,
    queue_index: Option<f64>,
    shuffle: bool,
    repeat: Option<RepeatMode>,
    playback_rate: Option<f64>,
    pitch_semitones: Option<f64>,
    pitch_control_mode: Option<PitchMode>,
}

pub(crate) fn import(data_dir: &Path) -> Option<Stored> {
    let path = data_dir.join(FILE);
    let bytes = fs::read(&path).ok()?;
    let doc = match parse_zustand(&bytes) {
        Ok(doc) => doc,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "[Player] old player file is unreadable");
            return None;
        }
    };
    if doc.version != VERSION && doc.version != EAR_VERSION {
        tracing::info!(
            version = doc.version,
            "[Player] old player file version is not imported"
        );
        return None;
    }
    let old: Old = match serde_json::from_value(doc.state) {
        Ok(old) => old,
        Err(error) => {
            tracing::warn!(%error, "[Player] old player state does not parse");
            return None;
        }
    };
    tracing::info!("[Player] queue imported from the old app file");
    Some(convert(old, doc.version == EAR_VERSION))
}

fn convert(old: Old, by_ear: bool) -> Stored {
    let volume = volume_of(old.volume, old.ear_volume, by_ear);
    let volume_before_mute = volume_of(old.volume_before_mute, old.ear_volume_before_mute, by_ear);
    let wanted = old
        .queue_index
        .filter(|index| *index >= 0.0)
        .map(|index| index as usize);
    let mut queue = Vec::new();
    let mut index = None;
    for (at, raw) in old.queue.into_iter().enumerate() {
        let Ok(track) = serde_json::from_value::<Track>(raw) else {
            continue;
        };
        if wanted == Some(at) {
            index = Some(queue.len());
        }
        queue.push(Arc::new(track));
    }
    let origins = old
        .queue_origins
        .into_iter()
        .filter_map(|(urn, origin)| {
            Some((urn, serde_json::from_value::<QueueOrigin>(origin).ok()?))
        })
        .collect();
    let defaults = Stored::default();
    Stored {
        volume: volume.unwrap_or(defaults.volume),
        volume_before_mute: volume_before_mute.unwrap_or(defaults.volume_before_mute),
        current: old
            .current_track
            .and_then(|raw| serde_json::from_value::<Track>(raw).ok())
            .map(Arc::new),
        queue,
        index,
        origins,
        context: old
            .queue_context
            .and_then(|raw| serde_json::from_value::<QueueContext>(raw).ok()),
        shuffle: old.shuffle,
        repeat: old.repeat.unwrap_or_default(),
        rate: old.playback_rate.map_or(defaults.rate, clamp_rate),
        pitch: old.pitch_semitones.map_or(defaults.pitch, clamp_pitch),
        pitch_mode: old.pitch_control_mode.unwrap_or_default(),
        ..defaults
    }
}

fn volume_of(linear: Option<f64>, ear: Option<f64>, by_ear: bool) -> Option<u32> {
    let value = match (by_ear, ear) {
        (true, Some(ear)) => ear,
        (true, None) => ear_volume(linear?),
        (false, _) => linear?,
    };
    clamp_volume(value)
}
