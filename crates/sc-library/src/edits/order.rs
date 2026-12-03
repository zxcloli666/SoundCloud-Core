use std::collections::BTreeSet;

use sc_i18n::text;
use sc_rpc::RpcError;
use sc_settings::TrackSort;
use serde_json::json;

use crate::LibraryNotice;
use crate::edits::playlist_error;
use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::sort::{LibraryArrangeMode, arrange_urns, sort_urns};

pub(crate) struct PendingOrder {
    seq: u64,
    base: Vec<String>,
    pub(crate) tracks: Vec<String>,
}

impl Library {
    pub async fn order_playlist(
        &self,
        playlist: &str,
        tracks: Vec<String>,
    ) -> Result<bool, RpcError> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let shown = self.list_items(&key).unwrap_or_default();
        let seq = {
            let mut edits = self.edits();
            let seq = edits.next();
            let base = edits
                .orders
                .remove(playlist)
                .map_or(shown, |pending| pending.base);
            edits.orders.insert(
                playlist.to_string(),
                PendingOrder {
                    seq,
                    base,
                    tracks: tracks.clone(),
                },
            );
            seq
        };
        let next_len = tracks.len();
        self.patch_list(&key, |query| {
            query.items = tracks;
            true
        });
        self.0.entities.update_playlist(playlist, |entity| {
            if entity.track_count as usize != next_len {
                entity.track_count = next_len as u32;
            }
        });
        tokio::time::sleep(self.0.timing.order_debounce).await;
        let tracks = match self.edits().orders.get(playlist) {
            Some(pending) if pending.seq == seq => pending.tracks.clone(),
            _ => return Ok(false),
        };
        let result = self
            .edit_tracks(playlist, &json!({ "order": tracks }))
            .await;
        let pending = {
            let mut edits = self.edits();
            match edits.orders.get(playlist) {
                Some(pending) if pending.seq == seq => edits.orders.remove(playlist),
                _ => None,
            }
        };
        match result {
            Ok(()) => {
                if let Some(pending) = &pending {
                    self.guard_playlist_tracks(playlist, tracks.clone());
                    if pending.base.len() != tracks.len() {
                        self.guard_playlist_track_count(playlist, tracks.len() as u32);
                    }
                }
                self.playlist_changed(playlist, pending.is_some());
                Ok(true)
            }
            Err(error) => {
                if let Some(pending) = pending {
                    let base_len = pending.base.len() as u32;
                    self.patch_list(&key, |query| {
                        query.items = pending.base;
                        true
                    });
                    self.0.entities.update_playlist(playlist, |entity| {
                        entity.track_count = base_len;
                    });
                }
                Err(playlist_error(&error))
            }
        }
    }

    pub async fn move_playlist_track(
        &self,
        playlist: &str,
        from: usize,
        to: usize,
    ) -> Result<bool, RpcError> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let mut tracks = self.list_items(&key).unwrap_or_default();
        if from == to || from >= tracks.len() || to >= tracks.len() {
            return Ok(false);
        }
        let item = tracks.remove(from);
        tracks.insert(to, item);
        self.order_playlist(playlist, tracks).await
    }

    pub async fn arrange_playlist(
        &self,
        playlist: &str,
        mode: LibraryArrangeMode,
    ) -> Result<Vec<String>, RpcError> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let previous = self.list_items(&key).unwrap_or_default();
        if previous.len() < 2 {
            return Ok(Vec::new());
        }
        let next = arrange_urns(&previous, mode, &self.0.entities);
        self.commit_playlist_arrangement(playlist, previous, next)
            .await
    }

    pub async fn save_playlist_sort(&self, playlist: &str) -> Result<Vec<String>, RpcError> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let sort = self.sort_for(&key);
        let previous = self.list_items(&key).unwrap_or_default();
        if sort == TrackSort::Default || previous.len() < 2 {
            return Ok(Vec::new());
        }
        let mut next = previous.clone();
        sort_urns(&mut next, sort, &self.0.entities);
        self.commit_playlist_arrangement(playlist, previous, next)
            .await
    }

    async fn commit_playlist_arrangement(
        &self,
        playlist: &str,
        previous: Vec<String>,
        next: Vec<String>,
    ) -> Result<Vec<String>, RpcError> {
        self.clear_playlist_sort(playlist);
        let saved = self.order_playlist(playlist, next).await?;
        if saved {
            self.edits()
                .order_undo
                .insert(playlist.to_string(), previous.clone());
            let lang = self.lang();
            self.0.notice.emit(&LibraryNotice::PlaylistArranged {
                urn: playlist.to_string(),
                message: text(lang, "library.arranged"),
                undo_label: text(lang, "library.undo"),
            });
        }
        Ok(previous)
    }

    pub async fn drop_playlist_copies(
        &self,
        playlist: &str,
        indices: &[usize],
    ) -> Result<Vec<String>, RpcError> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let previous = self.list_items(&key).unwrap_or_default();
        let dropped: BTreeSet<usize> = indices.iter().copied().collect();
        let next: Vec<String> = previous
            .iter()
            .enumerate()
            .filter(|(at, _)| !dropped.contains(at))
            .map(|(_, urn)| urn.clone())
            .collect();
        if next.len() == previous.len() {
            return Ok(Vec::new());
        }
        let saved = self.order_playlist(playlist, next).await?;
        if saved {
            self.edits()
                .order_undo
                .insert(playlist.to_string(), previous.clone());
            let lang = self.lang();
            self.0.notice.emit(&LibraryNotice::PlaylistDupesRemoved {
                urn: playlist.to_string(),
                message: text(lang, "library.dupes_removed"),
                undo_label: text(lang, "library.undo"),
            });
        }
        Ok(previous)
    }

    pub async fn undo_playlist_order(&self, playlist: &str) -> Result<bool, RpcError> {
        let Some(previous) = self.edits().order_undo.remove(playlist) else {
            return Ok(false);
        };
        match self.order_playlist(playlist, previous.clone()).await {
            Ok(saved) => Ok(saved),
            Err(error) => {
                self.edits()
                    .order_undo
                    .entry(playlist.to_string())
                    .or_insert(previous);
                Err(error)
            }
        }
    }

    fn clear_playlist_sort(&self, playlist: &str) {
        let had = self
            .0
            .settings
            .read(|settings| settings.playlist_sorts.contains_key(playlist));
        if !had {
            return;
        }
        let _ = self.0.settings.update(|settings| {
            settings.playlist_sorts.remove(playlist);
            Ok(())
        });
        lock(&self.0.sort_prefs).playlists.remove(playlist);
    }

    pub(crate) fn prune_order(&self, playlist: &str, track: &str) {
        if let Some(pending) = self.edits().orders.get_mut(playlist) {
            for list in [&mut pending.tracks, &mut pending.base] {
                if let Some(at) = list.iter().position(|urn| urn == track) {
                    list.remove(at);
                }
            }
        }
    }

    pub(crate) fn list_items(&self, key: &ListKey) -> Option<Vec<String>> {
        self.queries()
            .map
            .get(key)
            .filter(|query| query.loaded_at.is_some())
            .map(|query| query.items.clone())
    }

    pub(crate) fn complete_list_items(&self, key: &ListKey) -> Option<Vec<String>> {
        self.queries()
            .map
            .get(key)
            .filter(|query| query.loaded_at.is_some() && query.next.is_none())
            .map(|query| query.items.clone())
    }
}
