use std::collections::HashSet;

use sc_app::{Family, Slice};
use sc_i18n::Lang;
use serde::Serialize;

use crate::local::{Local, State};
use crate::model::{build_library_view, build_playlist_item, build_track_item, local_urn};
use crate::types::LocalImportState;
use crate::view::build_view_state;

impl Local {
    pub(crate) fn persist_and_sync(&self, state: &mut State, save_doc: bool) {
        if save_doc {
            self.0.doc.set(state.stored.clone());
        }
        self.sync_slices(state);
    }

    pub(crate) fn sync_slices(&self, state: &mut State) {
        let library = build_library_view(&state.stored, &state.missing);
        let view = build_view_state(&state.stored, &state.missing, &state.controls, state.lang);
        state.controls.playlist_id = view.playlist_id.clone();
        state.controls.selected_urns = view.selected_urns.clone();

        let live_urns: HashSet<String> =
            state.stored.tracks.keys().map(|id| local_urn(id)).collect();
        for existing in self.0.tracks.ids() {
            if !live_urns.contains(&existing) {
                self.0.tracks.remove(&existing);
            }
        }
        for (id, track) in &state.stored.tracks {
            let item = build_track_item(track, state.missing.contains(id), state.lang);
            let key = item.urn.clone();
            put_family(&self.0.tracks, &key, item);
        }

        let live_playlists: HashSet<&str> = state
            .stored
            .playlists
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        for existing in self.0.playlists.ids() {
            if !live_playlists.contains(existing.as_str()) {
                self.0.playlists.remove(&existing);
            }
        }
        for playlist in &state.stored.playlists {
            let item = build_playlist_item(playlist, &state.stored);
            let key = item.id.clone();
            put_family(&self.0.playlists, &key, item);
        }

        put_slice(&self.0.library, library);
        put_slice(&self.0.view, view);
    }

    pub(crate) fn sync_view_only(&self, state: &mut State) {
        let view = build_view_state(&state.stored, &state.missing, &state.controls, state.lang);
        state.controls.playlist_id = view.playlist_id.clone();
        state.controls.selected_urns = view.selected_urns.clone();
        put_slice(&self.0.view, view);
    }

    pub(crate) fn edit_import(&self, change: impl FnOnce(&mut LocalImportState)) {
        let mut state = self.lock();
        change(&mut state.import);
        put_slice(&self.0.import, state.import.clone());
    }

    pub(crate) fn set_language(&self, lang: Lang) {
        let changed = {
            let mut state = self.lock();
            if state.lang == lang {
                false
            } else {
                state.lang = lang;
                self.sync_slices(&mut state);
                true
            }
        };
        if changed {
            self.refresh_player_tracks();
        }
    }
}

pub(crate) fn put_slice<T: PartialEq + Serialize>(slice: &Slice<T>, next: T) {
    if slice.read(|cur| *cur != next) {
        slice.set(next);
    }
}

pub(crate) fn put_family<T: PartialEq + Serialize>(family: &Family<T>, id: &str, next: T) {
    if family.read(id, |cur| *cur != next).unwrap_or(true) {
        family.set(id, next);
    }
}
