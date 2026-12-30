use sc_api::Call;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

use crate::edits::playlist_error;
use crate::keys::{ListKey, segment};
use crate::library::Library;

const ANSWERED: [u16; 2] = [404, 409];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistPlace {
    Start,
    #[default]
    End,
}

impl Library {
    pub fn default_playlist_place(&self) -> PlaylistPlace {
        match self.0.settings.read(|settings| settings.playlist_place) {
            sc_settings::PlaylistPlace::Start => PlaylistPlace::Start,
            sc_settings::PlaylistPlace::End => PlaylistPlace::End,
        }
    }

    pub async fn add_to_playlist(
        &self,
        playlist: &str,
        track: &str,
        place: PlaylistPlace,
    ) -> Result<(), RpcError> {
        let body = match place {
            PlaylistPlace::Start => json!({ "order": [track] }),
            PlaylistPlace::End => json!({ "add": track }),
        };
        let tracks = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        if self
            .list_items(&tracks)
            .is_some_and(|items| items.iter().any(|urn| urn == track))
        {
            return self
                .edit_tracks(playlist, &body)
                .await
                .map_err(|error| playlist_error(&error));
        }
        let mut placed = false;
        self.patch_list(&tracks, |query| {
            match place {
                PlaylistPlace::Start => query.items.insert(0, track.to_string()),
                PlaylistPlace::End if query.next.is_none() => query.items.push(track.to_string()),
                PlaylistPlace::End => return false,
            }
            placed = true;
            true
        });
        self.mark_holder(track, playlist, true);
        let mut next_count = None;
        self.0.entities.update_playlist(playlist, |entity| {
            entity.track_count += 1;
            next_count = Some(entity.track_count);
        });
        if let Err(error) = self.edit_tracks(playlist, &body).await {
            if placed {
                self.patch_list(&tracks, |query| {
                    let at = match place {
                        PlaylistPlace::Start => query.items.iter().position(|urn| urn == track),
                        PlaylistPlace::End => query.items.iter().rposition(|urn| urn == track),
                    };
                    at.map(|at| query.items.remove(at)).is_some()
                });
            }
            self.mark_holder(track, playlist, false);
            self.0.entities.update_playlist(playlist, |entity| {
                entity.track_count = entity.track_count.saturating_sub(1)
            });
            return Err(playlist_error(&error));
        }
        if let Some(count) = next_count {
            self.guard_playlist_track_count(playlist, count);
        }
        if placed && let Some(items) = self.complete_list_items(&tracks) {
            self.guard_playlist_tracks(playlist, items);
        }
        self.playlist_changed(playlist, true);
        Ok(())
    }

    pub async fn add_tracks_to_playlist(
        &self,
        playlist: &str,
        tracks: &[String],
        place: PlaylistPlace,
    ) -> Result<usize, RpcError> {
        let tracks_key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let existing: Vec<String> = self.list_items(&tracks_key).unwrap_or_default();
        let existing_set: std::collections::HashSet<&str> =
            existing.iter().map(String::as_str).collect();
        let mut seen = std::collections::HashSet::new();
        let added: Vec<String> = tracks
            .iter()
            .map(|urn| urn.trim())
            .filter(|urn| {
                !urn.is_empty()
                    && !urn.starts_with("local:")
                    && !existing_set.contains(*urn)
                    && seen.insert(*urn)
            })
            .map(str::to_owned)
            .collect();
        if added.is_empty() {
            return Ok(0);
        }
        let body = match place {
            PlaylistPlace::Start => json!({ "order": added }),
            PlaylistPlace::End if added.len() == 1 => json!({ "add": added[0] }),
            PlaylistPlace::End => {
                let tail = match self.complete_list_items(&tracks_key) {
                    Some(items) => items.last().cloned(),
                    None => self
                        .collect_tracks(&tracks_key)
                        .await
                        .ok()
                        .and_then(|list| list.last().map(|t| t.urn.clone())),
                };
                match tail {
                    Some(anchor) => {
                        let mut seq = Vec::with_capacity(added.len() + 1);
                        seq.push(anchor);
                        seq.extend(added.iter().cloned());
                        json!({ "order": seq })
                    }
                    None => json!({ "order": added }),
                }
            }
        };
        let mut placed = false;
        self.patch_list(&tracks_key, |query| {
            match place {
                PlaylistPlace::Start => {
                    for (idx, urn) in added.iter().enumerate() {
                        query.items.insert(idx, urn.clone());
                    }
                }
                PlaylistPlace::End if query.next.is_none() => {
                    query.items.extend(added.iter().cloned());
                }
                PlaylistPlace::End => return false,
            }
            placed = true;
            true
        });
        for urn in &added {
            self.mark_holder(urn, playlist, true);
        }
        let count_delta = added.len() as u32;
        let mut next_count = None;
        self.0.entities.update_playlist(playlist, |entity| {
            entity.track_count = entity.track_count.saturating_add(count_delta);
            next_count = Some(entity.track_count);
        });
        if let Err(error) = self.edit_tracks(playlist, &body).await {
            if placed {
                self.patch_list(&tracks_key, |query| {
                    let mut changed = false;
                    for urn in &added {
                        let at = match place {
                            PlaylistPlace::Start => query.items.iter().position(|item| item == urn),
                            PlaylistPlace::End => query.items.iter().rposition(|item| item == urn),
                        };
                        if let Some(at) = at {
                            query.items.remove(at);
                            changed = true;
                        }
                    }
                    changed
                });
            }
            for urn in &added {
                self.mark_holder(urn, playlist, false);
            }
            self.0.entities.update_playlist(playlist, |entity| {
                entity.track_count = entity.track_count.saturating_sub(count_delta)
            });
            return Err(playlist_error(&error));
        }
        if let Some(count) = next_count {
            self.guard_playlist_track_count(playlist, count);
        }
        if placed && let Some(items) = self.complete_list_items(&tracks_key) {
            self.guard_playlist_tracks(playlist, items);
        }
        self.playlist_changed(playlist, true);
        Ok(added.len())
    }

    pub async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<(), RpcError> {
        let tracks = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let mut removed = None;
        let mut copies_left = false;
        self.patch_list(&tracks, |query| {
            let at = query.items.iter().position(|urn| urn == track);
            if let Some(at) = at {
                query.items.remove(at);
            }
            copies_left = query.items.iter().any(|urn| urn == track);
            removed = at;
            at.is_some()
        });
        self.prune_order(playlist, track);
        if !copies_left {
            self.mark_holder(track, playlist, false);
        }
        let mut next_count = None;
        self.0.entities.update_playlist(playlist, |entity| {
            entity.track_count = entity.track_count.saturating_sub(1);
            next_count = Some(entity.track_count);
        });
        let result = self
            .edit_tracks(playlist, &json!({ "remove": track }))
            .await;
        if let Err(error) = result {
            if let Some(at) = removed {
                self.patch_list(&tracks, |query| {
                    let at = at.min(query.items.len());
                    query.items.insert(at, track.to_string());
                    true
                });
            }
            self.mark_holder(track, playlist, true);
            self.0
                .entities
                .update_playlist(playlist, |entity| entity.track_count += 1);
            return Err(playlist_error(&error));
        }
        if let Some(count) = next_count {
            self.guard_playlist_track_count(playlist, count);
        }
        if removed.is_some()
            && let Some(items) = self.complete_list_items(&tracks)
        {
            self.guard_playlist_tracks(playlist, items);
        }
        self.playlist_changed(playlist, false);
        Ok(())
    }

    pub(crate) async fn edit_tracks(
        &self,
        playlist: &str,
        body: &Value,
    ) -> Result<(), sc_api::ApiError> {
        let path = format!("/playlists/{}/tracks", segment(playlist));
        self.write(Call::post(path).json(body).silent(&ANSWERED))
            .await
    }

    pub(crate) fn playlist_changed(&self, playlist: &str, tracks: bool) {
        self.invalidate(|key| match key {
            ListKey::Playlist { urn } | ListKey::PlaylistHead { urn } => urn == playlist,
            ListKey::PlaylistTracks { urn } => tracks && urn == playlist,
            ListKey::MyPlaylists => true,
            _ => false,
        });
    }

    fn mark_holder(&self, track: &str, playlist: &str, inside: bool) {
        let key = ListKey::PlaylistsWith {
            urn: track.to_string(),
        };
        self.patch_list(&key, |query| {
            let known = query.items.iter().any(|urn| urn == playlist);
            match (inside, known) {
                (true, false) => query.items.push(playlist.to_string()),
                (false, true) => query.items.retain(|urn| urn != playlist),
                _ => return false,
            }
            true
        });
    }
}
