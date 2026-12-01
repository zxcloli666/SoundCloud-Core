use std::collections::HashSet;

use sc_rpc::RpcError;

use crate::local::Local;
use crate::model::{build_playlist_item, normalize_id};
use crate::stored::{StoredPlaylist, now_ms};
use crate::text::playlist_add_message;
use crate::types::{LocalPlaylistAddResult, LocalPlaylistItem};

const MAX_TITLE_CHARS: usize = 80;

impl Local {
    pub(crate) fn create_playlist(
        &self,
        title: String,
        track_ids: Vec<String>,
    ) -> Result<LocalPlaylistItem, RpcError> {
        let title = clean_title(&title)?;
        let mut state = self.lock();
        let id = new_playlist_id(&state.stored.playlists);
        let mut seen = HashSet::new();
        let valid_ids: Vec<String> = track_ids
            .into_iter()
            .map(|raw| normalize_id(&raw).to_string())
            .filter(|id| state.stored.tracks.contains_key(id) && seen.insert(id.clone()))
            .collect();
        let playlist = StoredPlaylist {
            id,
            title,
            track_ids: valid_ids,
            created_at: now_ms(),
        };
        let item = build_playlist_item(&playlist, &state.stored);
        state.stored.playlists.push(playlist);
        self.persist_and_sync(&mut state, true);
        Ok(item)
    }

    pub(crate) fn rename_playlist(
        &self,
        id: &str,
        title: String,
    ) -> Result<LocalPlaylistItem, RpcError> {
        let title = clean_title(&title)?;
        let mut state = self.lock();
        let Some(pos) = state.stored.playlists.iter().position(|p| p.id == id) else {
            return Err(RpcError::new("not_found", "local playlist not found"));
        };
        let changed = state.stored.playlists[pos].title != title;
        if changed {
            state.stored.playlists[pos].title = title;
        }
        let item = build_playlist_item(&state.stored.playlists[pos], &state.stored);
        if changed {
            self.persist_and_sync(&mut state, true);
        }
        Ok(item)
    }

    pub(crate) fn delete_playlist(&self, id: &str) -> Result<(), RpcError> {
        let mut state = self.lock();
        let Some(pos) = state.stored.playlists.iter().position(|p| p.id == id) else {
            return Err(RpcError::new("not_found", "local playlist not found"));
        };
        state.stored.playlists.remove(pos);
        if state.controls.playlist_id.as_deref() == Some(id) {
            state.controls.playlist_id = None;
            state.controls.selected_urns.clear();
        }
        self.persist_and_sync(&mut state, true);
        Ok(())
    }

    pub(crate) fn add_to_playlist(
        &self,
        id: &str,
        track_ids: Vec<String>,
    ) -> Result<LocalPlaylistAddResult, RpcError> {
        let mut state = self.lock();
        let Some(pos) = state.stored.playlists.iter().position(|p| p.id == id) else {
            return Err(RpcError::new("not_found", "local playlist not found"));
        };
        let existing: HashSet<String> = state.stored.playlists[pos]
            .track_ids
            .iter()
            .cloned()
            .collect();
        let mut seen = HashSet::new();
        let mut fresh = Vec::new();
        let mut already = 0usize;

        for raw in track_ids {
            let tid = normalize_id(&raw).to_string();
            if !state.stored.tracks.contains_key(&tid) || !seen.insert(tid.clone()) {
                continue;
            }
            if existing.contains(&tid) {
                already += 1;
            } else {
                fresh.push(tid);
            }
        }

        let added = fresh.len();
        let title = state.stored.playlists[pos].title.clone();
        let message = playlist_add_message(state.lang, &title, added);
        if added > 0 {
            state.stored.playlists[pos].track_ids.extend(fresh);
            self.persist_and_sync(&mut state, true);
        }
        Ok(LocalPlaylistAddResult {
            added,
            already,
            message,
        })
    }

    pub(crate) fn remove_from_playlist(
        &self,
        id: &str,
        track_ids: Vec<String>,
    ) -> Result<(), RpcError> {
        let mut state = self.lock();
        let Some(pos) = state.stored.playlists.iter().position(|p| p.id == id) else {
            return Err(RpcError::new("not_found", "local playlist not found"));
        };
        let drop_ids: HashSet<String> = track_ids
            .into_iter()
            .map(|raw| normalize_id(&raw).to_string())
            .collect();
        let before = state.stored.playlists[pos].track_ids.len();
        state.stored.playlists[pos]
            .track_ids
            .retain(|tid| !drop_ids.contains(tid));
        if state.stored.playlists[pos].track_ids.len() != before {
            self.persist_and_sync(&mut state, true);
        }
        Ok(())
    }

    pub(crate) fn reorder_playlist(
        &self,
        id: &str,
        track_ids: Vec<String>,
    ) -> Result<(), RpcError> {
        let mut state = self.lock();
        let Some(pos) = state.stored.playlists.iter().position(|p| p.id == id) else {
            return Err(RpcError::new("not_found", "local playlist not found"));
        };
        let next = reorder_existing(&state.stored.playlists[pos].track_ids, &track_ids);
        if next == state.stored.playlists[pos].track_ids {
            return Ok(());
        }
        state.stored.playlists[pos].track_ids = next;
        self.persist_and_sync(&mut state, true);
        Ok(())
    }
}

pub(crate) fn reorder_existing(current: &[String], requested: &[String]) -> Vec<String> {
    let valid: HashSet<&str> = current.iter().map(String::as_str).collect();
    let mut seen = HashSet::with_capacity(current.len());
    let mut out = Vec::with_capacity(current.len());
    for raw in requested {
        let id = normalize_id(raw);
        if valid.contains(id) && seen.insert(id.to_string()) {
            out.push(id.to_string());
        }
    }
    for id in current {
        if seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    out
}

fn clean_title(raw: &str) -> Result<String, RpcError> {
    let trimmed: String = raw.trim().chars().take(MAX_TITLE_CHARS).collect();
    if trimmed.is_empty() {
        return Err(RpcError::new("invalid", "playlist title cannot be empty"));
    }
    Ok(trimmed)
}

fn new_playlist_id(existing: &[StoredPlaylist]) -> String {
    loop {
        let id = format!("{:x}{:06x}", now_ms(), fastrand::u32(0..0x0100_0000));
        if !existing.iter().any(|p| p.id == id) {
            return id;
        }
    }
}
