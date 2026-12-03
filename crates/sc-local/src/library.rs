use std::collections::HashSet;
use std::sync::{Arc, PoisonError};

use sc_rpc::RpcError;

use crate::covers::remove_covers;
use crate::fs::{path_key, under_folder};
use crate::local::{Local, State};
use crate::model::{local_urn, normalize_id};
use crate::playlists::reorder_existing;
use crate::scan::folder_id_for_path;
use crate::stored::unique_paths;

impl Local {
    pub(crate) fn remove_tracks(&self, ids: Vec<String>) {
        let drop_ids: HashSet<String> = ids
            .into_iter()
            .map(|raw| normalize_id(&raw).to_string())
            .collect();
        if drop_ids.is_empty() {
            return;
        }
        let removed: Vec<(String, u64)> = {
            let mut state = self.lock();
            let mut removed_ids = Vec::new();
            let mut removed_paths = Vec::new();
            for id in &drop_ids {
                if let Some(track) = state.stored.tracks.remove(id) {
                    state.touch_track(id);
                    let rev = state.bump_cover_rev(id);
                    state.note_excluded(path_key(&track.path));
                    removed_ids.push((id.clone(), rev));
                    removed_paths.push(track.path);
                }
            }
            if removed_ids.is_empty() {
                return;
            }
            drop_from_collections(&mut state, &drop_ids);
            let mut excluded = std::mem::take(&mut state.stored.excluded);
            excluded.extend(removed_paths);
            state.stored.excluded = unique_paths(excluded);
            self.persist_and_sync(&mut state, true);
            removed_ids
        };
        self.forget_covers(removed);
    }

    pub(crate) fn remove_folder(&self, folder_id: &str) -> Result<Vec<String>, RpcError> {
        let (removed_covers, removed_urns) = {
            let mut state = self.lock();
            let Some(pos) = state
                .stored
                .folders
                .iter()
                .position(|folder| folder_id_for_path(folder) == folder_id)
            else {
                return Err(RpcError::new("not_found", "folder not found"));
            };
            let folder = state.stored.folders.remove(pos);
            let removed_ids: Vec<String> = state
                .stored
                .tracks
                .values()
                .filter(|track| under_folder(&track.path, &folder))
                .map(|track| track.id.clone())
                .collect();
            let drop_set: HashSet<String> = removed_ids.iter().cloned().collect();
            let mut removed_covers = Vec::with_capacity(removed_ids.len());
            for id in &removed_ids {
                state.stored.tracks.remove(id);
                state.touch_track(id);
                let rev = state.bump_cover_rev(id);
                removed_covers.push((id.clone(), rev));
            }
            drop_from_collections(&mut state, &drop_set);
            state
                .stored
                .excluded
                .retain(|path| !under_folder(path, &folder));
            self.persist_and_sync(&mut state, true);
            let removed_urns = removed_ids.iter().map(|id| local_urn(id)).collect();
            (removed_covers, removed_urns)
        };
        self.forget_covers(removed_covers);
        Ok(removed_urns)
    }

    pub(crate) fn reorder(&self, ids: Vec<String>) {
        let mut state = self.lock();
        let next = reorder_existing(&state.stored.order, &ids);
        if next == state.stored.order {
            return;
        }
        state.stored.order = next;
        self.persist_and_sync(&mut state, true);
    }

    pub(crate) fn forget_covers(&self, items: Vec<(String, u64)>) {
        if items.is_empty() {
            return;
        }
        let weak_state = Arc::downgrade(&self.0.state);
        let cover_lock = self.0.cover_lock.clone();
        let dir = self.0.covers_dir.clone();
        self.0.runtime.spawn_blocking(move || {
            let _cover = cover_lock.lock().unwrap_or_else(PoisonError::into_inner);
            if !dir.is_dir() {
                return;
            }
            let to_delete: Vec<String> = {
                let Some(state_arc) = weak_state.upgrade() else {
                    return;
                };
                let state = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
                items
                    .into_iter()
                    .filter(|(id, rev)| {
                        state.cover_rev.get(id) == Some(rev)
                            && !state.stored.tracks.contains_key(id)
                    })
                    .map(|(id, _)| id)
                    .collect()
            };
            for id in to_delete {
                remove_covers(&dir, &id);
            }
        });
    }
}

fn drop_from_collections(state: &mut State, drop_ids: &HashSet<String>) {
    state.stored.order.retain(|id| !drop_ids.contains(id));
    for id in drop_ids {
        state.missing.remove(id);
    }
    for playlist in &mut state.stored.playlists {
        playlist.track_ids.retain(|id| !drop_ids.contains(id));
    }
}
