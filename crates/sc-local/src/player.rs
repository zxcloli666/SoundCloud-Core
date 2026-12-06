use std::path::PathBuf;
use std::pin::Pin;

use sc_model::Track;
use sc_player::LocalFiles;
use sc_rpc::RpcError;

use crate::args::LocalPlayScope;
use crate::local::Local;
use crate::model::{local_id_of, local_urn, normalize_id, track_to_model};

impl Local {
    pub(crate) fn refresh_player_tracks(&self) {
        let Some(player) = &self.0.player else {
            return;
        };
        let tracks: Vec<Track> = {
            let state = self.lock();
            state
                .stored
                .tracks
                .values()
                .map(|track| track_to_model(track, state.lang))
                .collect()
        };
        if !tracks.is_empty() {
            player.replace_tracks(tracks);
        }
    }

    pub(crate) fn reveal(&self, id: &str) -> Result<(), RpcError> {
        let path = {
            let state = self.lock();
            let id = normalize_id(id);
            state
                .stored
                .tracks
                .get(id)
                .map(|track| PathBuf::from(&track.path))
        }
        .ok_or_else(|| RpcError::new("not_found", "local track not found"))?;
        self.0.opener.reveal_path(&path)?;
        Ok(())
    }

    pub fn play(
        &self,
        id: Option<String>,
        scope: LocalPlayScope,
        playlist_id: Option<String>,
        urns: Option<Vec<String>>,
        shuffle: bool,
    ) -> Result<(), RpcError> {
        let Some(player) = &self.0.player else {
            return Err(RpcError::new("unavailable", "player is not attached"));
        };
        let (first, queue) = {
            let state = self.lock();
            let list: Vec<String> = match urns {
                Some(list) => list
                    .into_iter()
                    .map(|raw| normalize_id(&raw).to_string())
                    .filter(|tid| {
                        state.stored.tracks.contains_key(tid) && !state.missing.contains(tid)
                    })
                    .collect(),
                None => match scope {
                    LocalPlayScope::View => self
                        .0
                        .view
                        .get()
                        .playable_urns
                        .into_iter()
                        .map(|urn| normalize_id(&urn).to_string())
                        .collect(),
                    LocalPlayScope::Library => state
                        .stored
                        .order
                        .iter()
                        .filter(|tid| {
                            state.stored.tracks.contains_key(*tid) && !state.missing.contains(*tid)
                        })
                        .cloned()
                        .collect(),
                    LocalPlayScope::Playlist => {
                        let pid = playlist_id
                            .as_deref()
                            .or(state.controls.playlist_id.as_deref());
                        pid.and_then(|pid| state.stored.playlists.iter().find(|p| p.id == pid))
                            .map(|pl| {
                                pl.track_ids
                                    .iter()
                                    .filter(|tid| {
                                        state.stored.tracks.contains_key(*tid)
                                            && !state.missing.contains(*tid)
                                    })
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default()
                    }
                },
            };
            let mut queue: Vec<Track> = list
                .iter()
                .filter_map(|tid| {
                    state
                        .stored
                        .tracks
                        .get(tid)
                        .map(|track| track_to_model(track, state.lang))
                })
                .collect();
            if shuffle && queue.len() > 1 {
                fastrand::shuffle(&mut queue);
            }
            let target = match id {
                Some(raw) => {
                    let tid = normalize_id(&raw);
                    if state.missing.contains(tid) {
                        return Err(RpcError::new("missing", "local file is missing"));
                    }
                    let target_urn = local_urn(tid);
                    if shuffle && let Some(pos) = queue.iter().position(|t| t.urn == target_urn) {
                        queue.swap(0, pos);
                    }
                    queue
                        .iter()
                        .find(|t| t.urn == target_urn)
                        .cloned()
                        .or_else(|| {
                            state
                                .stored
                                .tracks
                                .get(tid)
                                .map(|track| track_to_model(track, state.lang))
                        })
                }
                None => queue.first().cloned(),
            };
            (target, queue)
        };
        let Some(track) = first else {
            return Err(RpcError::new("empty", "no playable local tracks"));
        };
        let queue = if queue.iter().any(|t| t.urn == track.urn) {
            queue
        } else {
            vec![track.clone()]
        };
        player.play(track, Some(queue), None);
        Ok(())
    }

    pub(crate) fn play_next(&self, ids: Vec<String>) -> Result<usize, RpcError> {
        let Some(player) = &self.0.player else {
            return Err(RpcError::new("unavailable", "player is not attached"));
        };
        let tracks: Vec<Track> = {
            let state = self.lock();
            ids.into_iter()
                .filter_map(|raw| {
                    let tid = normalize_id(&raw);
                    if state.missing.contains(tid) {
                        return None;
                    }
                    state
                        .stored
                        .tracks
                        .get(tid)
                        .map(|track| track_to_model(track, state.lang))
                })
                .collect()
        };
        let count = tracks.len();
        if count > 0 {
            player.add_next(tracks);
        }
        Ok(count)
    }
}

impl LocalFiles for Local {
    fn path(&self, urn: &str) -> Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>> {
        let path = local_id_of(urn).and_then(|id| {
            let state = self.lock();
            state
                .stored
                .tracks
                .get(id)
                .map(|track| PathBuf::from(&track.path))
        });
        Box::pin(async move { path })
    }

    fn missing(&self, urn: &str) {
        let Some(id) = local_id_of(urn) else {
            return;
        };
        let mut state = self.lock();
        if !state.stored.tracks.contains_key(id) {
            return;
        }
        state.touch_track(id);
        if state.missing.insert(id.to_string()) {
            self.sync_slices(&mut state);
        }
    }

    fn duration(&self, urn: &str, seconds: f64) {
        let Some(id) = local_id_of(urn) else {
            return;
        };
        let duration_ms = if seconds.is_finite() && seconds > 0.0 {
            let ms = (seconds * 1000.0).round() as u64;
            (ms > 0).then_some(ms)
        } else {
            None
        };
        let updated = {
            let mut state = self.lock();
            let lang = state.lang;
            if !state.stored.tracks.contains_key(id) {
                return;
            }
            let was_missing = state.missing.remove(id);
            if was_missing {
                state.touch_track(id);
            }
            let should_update =
                duration_ms.is_some_and(|ms| match state.stored.tracks[id].duration_ms {
                    None => true,
                    Some(prev) => prev.abs_diff(ms) >= 1000,
                });
            if should_update {
                let ms = duration_ms.unwrap();
                let track = state.stored.tracks.get_mut(id).unwrap();
                track.duration_ms = Some(ms);
                let model = track_to_model(track, lang);
                state.touch_track(id);
                self.persist_and_sync(&mut state, true);
                Some(model)
            } else if was_missing {
                self.sync_slices(&mut state);
                None
            } else {
                None
            }
        };
        if let Some(model) = updated
            && let Some(player) = &self.0.player
        {
            player.replace_track(model);
        }
    }
}
