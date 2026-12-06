use std::sync::Arc;

use super::Import;
use crate::matcher::CHUNK_SIZE;
use crate::matcher_finder::{fetch_tracks_by_urns, finder_query};
use crate::stored_session::StoredSession;
use crate::types::{ImportPhase, ImportProgress, ImportRowChunk, ImportStage};

impl Import {
    pub(crate) fn restore_session(&self, epoch: u64) {
        let owner = self.lock().owner.clone();
        let Some(session) = self.0.session_doc.read(|doc| doc.of(&owner)) else {
            return;
        };
        if session.rows.is_empty() {
            return;
        }
        let mut rows = session.rows;
        rows.sort_by_key(|row| row.position);
        for row in &mut rows {
            if row.finder_query.is_empty() {
                row.finder_query = finder_query(&row.artist, &row.title);
            }
        }
        let found = rows.iter().filter(|row| row.urn.is_some()).count();
        let not_found = rows.len().saturating_sub(found);
        let urns: Vec<String> = rows.iter().filter_map(|row| row.urn.clone()).collect();
        let chunks: Vec<ImportRowChunk> = rows
            .chunks(CHUNK_SIZE)
            .enumerate()
            .map(|(index, slice)| ImportRowChunk {
                index,
                rows: slice.to_vec(),
            })
            .collect();
        {
            let mut state = self.lock();
            if state.epoch != epoch || state.phase != ImportPhase::Idle {
                return;
            }
            state.phase = ImportPhase::Review;
            state.kind = Some(session.kind);
            state.title = session.title.clone();
            state.destination = session.destination;
            state.progress = Some(ImportProgress {
                stage: ImportStage::Matching,
                title: session.title,
                total: session.total.max(rows.len()),
                current: rows.len(),
                found,
                not_found,
                errors: 0,
                partial: false,
                eta_ms: None,
            });
            state.rows = rows;
            for chunk in chunks {
                self.publish_chunk(&mut state, chunk);
            }
            self.publish_state_with(&state);
        }
        if !urns.is_empty() {
            self.remember_details(epoch, urns);
        }
    }

    pub(crate) fn remember_details(&self, epoch: u64, urns: Vec<String>) {
        let weak = Arc::downgrade(&self.0);
        let api = self.0.api.clone();
        self.0.runtime.spawn(async move {
            let tracks = fetch_tracks_by_urns(&api, &urns).await;
            if tracks.is_empty() {
                return;
            }
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let import = Import(inner);
            if import.lock().epoch == epoch {
                import.0.library.remember_tracks(&tracks);
            }
        });
    }

    pub(crate) fn clear_session(&self, owner: &str) {
        if self.0.session_doc.read(|doc| doc.of(owner).is_some()) {
            self.0.session_doc.update(|doc| doc.remove(owner));
        }
    }

    pub(crate) fn persist_session_now(&self) {
        let state = self.lock();
        if state.phase != ImportPhase::Review || state.owner.is_empty() {
            return;
        }
        let Some(kind) = state.kind else {
            return;
        };
        let snapshot = StoredSession {
            owner: state.owner.clone(),
            kind,
            title: state.title.clone(),
            rows: state.rows.clone(),
            destination: state.destination.clone(),
            total: state
                .progress
                .as_ref()
                .map_or(state.rows.len(), |p| p.total),
            at: self.0.clock.now_ms(),
        };
        let unchanged = self.0.session_doc.read(|doc| {
            doc.of(&snapshot.owner).is_some_and(|old| {
                StoredSession {
                    at: snapshot.at,
                    ..old
                } == snapshot
            })
        });
        if !unchanged {
            self.0.session_doc.update(|doc| doc.put(snapshot));
        }
    }

    pub(crate) fn schedule_persist_session(&self) {
        let delay = self.0.timing.session_persist_delay;
        let weak = Arc::downgrade(&self.0);
        let task = self.0.runtime.spawn(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            if let Some(inner) = weak.upgrade() {
                Import(inner).persist_session_now();
            }
        });
        let mut state = self.lock();
        if let Some(old) = state.persist_timer.replace(task.abort_handle()) {
            old.abort();
        }
    }
}
