use std::collections::BTreeSet;

use sc_rpc::RpcError;
use serde_json::json;

use crate::edits::playlist_error;
use crate::keys::ListKey;
use crate::library::Library;

pub(crate) struct PendingOrder {
    seq: u64,
    base: Vec<String>,
    tracks: Vec<String>,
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
        self.patch_list(&key, |query| {
            query.items = tracks;
            true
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
                self.playlist_changed(playlist, pending.is_some());
                Ok(true)
            }
            Err(error) => {
                if let Some(pending) = pending {
                    self.patch_list(&key, |query| {
                        query.items = pending.base;
                        true
                    });
                }
                Err(playlist_error(&error))
            }
        }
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
        self.order_playlist(playlist, next).await?;
        Ok(previous)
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
}
