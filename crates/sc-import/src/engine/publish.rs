use super::{Import, RuntimeState};
use crate::sync_types::ImportSyncState;
use crate::types::ImportRowChunk;

impl Import {
    pub(crate) fn publish_state_with(&self, state: &RuntimeState) {
        let next = state.view();
        if self.0.state_slice.read(|shown| *shown != next) {
            self.0.state_slice.set(next);
        }
    }

    pub(crate) fn publish_state(&self) {
        let state = self.lock();
        self.publish_state_with(&state);
    }

    pub(crate) fn publish_history_with(&self, state: &RuntimeState) {
        let next = self.0.doc.read(|stored| stored.history_of(&state.owner));
        if self.0.history_slice.read(|shown| *shown != next) {
            self.0.history_slice.set(next);
        }
    }

    pub(crate) fn publish_sync_with(&self, state: &RuntimeState) {
        let next = ImportSyncState {
            entries: self.0.doc.read(|stored| stored.sync_views(&state.owner)),
            running: state.sync_running.clone(),
            enabling: state.sync_enabling.clone(),
            ym_connected: state.ym_connected,
            premium: state.premium,
        };
        if self.0.sync_slice.read(|shown| *shown != next) {
            self.0.sync_slice.set(next);
        }
    }

    pub(crate) fn publish_chunk(&self, state: &mut RuntimeState, chunk: ImportRowChunk) {
        state.published_chunks = state.published_chunks.max(chunk.index + 1);
        let id = chunk.index.to_string();
        let unchanged = self.0.chunks.read(&id, |shown| *shown == chunk) == Some(true);
        if !unchanged {
            self.0.chunks.set(&id, chunk);
        }
    }

    pub(crate) fn remove_chunks(&self, state: &mut RuntimeState) {
        let count = std::mem::take(&mut state.published_chunks);
        for index in 0..count {
            self.0.chunks.remove(&index.to_string());
        }
    }
}
