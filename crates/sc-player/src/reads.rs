use std::sync::Arc;

use sc_model::Track;

use crate::player::Player;
use crate::types::RepeatMode;
use crate::view::{PlayerNow, PlayerQueue};

impl Player {
    pub fn current(&self) -> Option<Arc<Track>> {
        self.read(|state| state.current.clone())
    }

    pub fn now(&self) -> PlayerNow {
        self.0.now.get()
    }

    pub fn queue(&self) -> PlayerQueue {
        self.0.queue.get()
    }

    pub fn playing_copy(&self) -> Option<String> {
        let slice = self.0.app_store.get(crate::deck::DECK_KEY)?;
        if !slice.value.get("copy")?.as_bool()? {
            return None;
        }
        slice.value.get("file")?.as_str().map(str::to_owned)
    }

    pub fn tracks(&self) -> Vec<Arc<Track>> {
        self.read(|state| state.queue.tracks.clone())
    }

    pub fn upcoming(&self) -> Option<Arc<Track>> {
        let state = self.state();
        if state.queue.repeat == RepeatMode::One {
            return state.current.clone();
        }
        let wrap = state.queue.repeat == RepeatMode::All;
        let inputs = self.inputs();
        let (found, _) = state.queue.forward(wrap, &|track| inputs.skips(track));
        found.map(|at| state.queue.tracks[at].clone())
    }
}
