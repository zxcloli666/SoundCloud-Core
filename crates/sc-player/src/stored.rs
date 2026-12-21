use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use sc_model::Track;
use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

use crate::legacy;
use crate::queue::Queue;
use crate::sound::{RATE_DEFAULT, VOLUME_MAX, VOLUME_START, clamp_pitch, clamp_rate};
use crate::state::State;
use crate::types::{PitchMode, QueueContext, QueueOrigin, RepeatMode};

pub const QUEUE_BEHIND: usize = 30;
pub const QUEUE_WINDOW: usize = 300;

const DOC_NAME: &str = "player";
const DOC_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct Stored {
    pub volume: u32,
    #[serde(alias = "volumeBeforeMute")]
    pub volume_before_mute: u32,
    pub current: Option<Arc<Track>>,
    pub queue: Vec<Arc<Track>>,
    pub index: Option<usize>,
    pub detached: bool,
    pub original: Option<Vec<String>>,
    pub origins: BTreeMap<String, QueueOrigin>,
    pub context: Option<QueueContext>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub rate: f64,
    pub pitch: f64,
    #[serde(alias = "pitchMode")]
    pub pitch_mode: PitchMode,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            volume: VOLUME_START,
            volume_before_mute: VOLUME_START,
            current: None,
            queue: Vec::new(),
            index: None,
            detached: false,
            original: None,
            origins: BTreeMap::new(),
            context: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            rate: RATE_DEFAULT,
            pitch: 0.0,
            pitch_mode: PitchMode::Auto,
        }
    }
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<Stored>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<Stored>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::import(data_dir) {
        doc.set(imported);
    }
    Ok(doc)
}

impl Stored {
    pub fn of(state: &State) -> Self {
        let queue = &state.queue;
        let start = queue
            .index
            .map_or(0, |index| index.saturating_sub(QUEUE_BEHIND));
        let end = (start + QUEUE_WINDOW).min(queue.tracks.len());
        let window = queue.tracks.get(start..end).unwrap_or_default().to_vec();
        let kept: HashSet<&str> = window.iter().map(|track| track.urn.as_str()).collect();
        let original = queue.original.as_ref().map(|original| {
            original
                .iter()
                .filter(|track| kept.contains(track.urn.as_str()))
                .map(|track| track.urn.clone())
                .collect()
        });
        let origins = queue
            .origins
            .iter()
            .filter(|(urn, _)| kept.contains(urn.as_str()))
            .map(|(urn, origin)| (urn.clone(), *origin))
            .collect();
        Self {
            volume: state.volume,
            volume_before_mute: state.volume_before_mute,
            current: state.current.clone(),
            index: queue.index.map(|index| index - start),
            detached: queue.detached,
            queue: window,
            original,
            origins,
            context: queue.context.clone(),
            shuffle: queue.shuffle,
            repeat: queue.repeat,
            rate: state.rate,
            pitch: state.pitch,
            pitch_mode: state.pitch_mode,
        }
    }

    pub fn into_state(self) -> State {
        let len = self.queue.len();
        let index = self
            .index
            .filter(|&index| index < len || (self.detached && index == len));
        let by_urn: HashMap<&str, &Arc<Track>> = self
            .queue
            .iter()
            .map(|track| (track.urn.as_str(), track))
            .collect();
        let original = self.original.as_ref().map(|urns| {
            urns.iter()
                .filter_map(|urn| by_urn.get(urn.as_str()).map(|track| Arc::clone(track)))
                .collect()
        });
        let queue = Queue {
            original,
            index,
            detached: self.detached && index.is_some(),
            origins: self.origins.into_iter().collect(),
            context: self.context,
            shuffle: self.shuffle,
            repeat: self.repeat,
            tracks: self.queue,
            ..Queue::default()
        };
        State {
            queue,
            current: self.current,
            volume: self.volume.min(VOLUME_MAX),
            volume_before_mute: self.volume_before_mute.min(VOLUME_MAX),
            rate: clamp_rate(self.rate),
            pitch: clamp_pitch(self.pitch),
            pitch_mode: self.pitch_mode,
            ..State::default()
        }
    }
}
