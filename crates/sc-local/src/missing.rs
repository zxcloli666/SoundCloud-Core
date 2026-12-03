use std::path::PathBuf;
use std::sync::{Arc, Weak};

use crate::local::{Inner, Local, State};
use crate::model::local_urn;

impl Local {
    pub async fn check_missing(&self) -> Vec<String> {
        self.check_missing_inner().await
    }

    pub(crate) async fn check_missing_weak(weak: Weak<Inner>) {
        let (entries, fs, runtime) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let local = Local(inner);
            let entries = snapshot_entries(&local.lock());
            (entries, Arc::clone(&local.0.fs), local.0.runtime.clone())
        };
        let Ok(results) = runtime
            .spawn_blocking(move || {
                entries
                    .into_iter()
                    .map(|(id, path, rev)| (id, fs.exists(&path), rev))
                    .collect::<Vec<(String, bool, u64)>>()
            })
            .await
        else {
            return;
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let local = Local(inner);
        let mut state = local.lock();
        if apply_missing(&mut state, results) {
            local.sync_slices(&mut state);
        }
    }

    pub(crate) async fn check_missing_inner(&self) -> Vec<String> {
        let entries = snapshot_entries(&self.lock());
        let fs = Arc::clone(&self.0.fs);
        let checked = self
            .0
            .runtime
            .spawn_blocking(move || {
                entries
                    .into_iter()
                    .map(|(id, path, rev)| (id, fs.exists(&path), rev))
                    .collect::<Vec<(String, bool, u64)>>()
            })
            .await;

        let results = match checked {
            Ok(results) => results,
            Err(error) => {
                tracing::warn!(%error, "[Local] missing check task failed");
                return missing_urns(&self.lock());
            }
        };

        let mut state = self.lock();
        if apply_missing(&mut state, results) {
            self.sync_slices(&mut state);
        }
        missing_urns(&state)
    }
}

fn snapshot_entries(state: &State) -> Vec<(String, PathBuf, u64)> {
    state
        .stored
        .tracks
        .values()
        .map(|track| {
            let rev = state.track_rev.get(&track.id).copied().unwrap_or(0);
            (track.id.clone(), PathBuf::from(&track.path), rev)
        })
        .collect()
}

fn apply_missing(state: &mut State, results: Vec<(String, bool, u64)>) -> bool {
    let mut changed = false;
    for (id, exists, snap_rev) in results {
        if !state.stored.tracks.contains_key(&id) {
            continue;
        }
        if state.track_rev.get(&id).copied().unwrap_or(0) != snap_rev {
            continue;
        }
        if exists {
            changed |= state.missing.remove(&id);
        } else {
            changed |= state.missing.insert(id);
        }
    }
    changed
}

fn missing_urns(state: &State) -> Vec<String> {
    state
        .stored
        .order
        .iter()
        .filter(|id| state.missing.contains(*id))
        .map(|id| local_urn(id))
        .collect()
}
