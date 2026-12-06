use sc_model::Track;
use sc_player::QueueContextKind;

use crate::discovery::filter::{query_terms, track_matches};
use crate::keys::{ArtistRole, ListKey, TracksSort};
use crate::library::Library;
use crate::pages::group_tracks_by_year;

impl Library {
    pub fn toggle_track_play(&self, urn: &str) -> bool {
        let player = &self.0.player;
        let now = player.now();
        let is_this =
            now.track.as_deref() == Some(urn) || player.playing_copy().as_deref() == Some(urn);
        if is_this {
            if now.playing {
                player.pause();
            } else {
                player.resume();
            }
            return true;
        }
        let Some(track) = self.0.entities.track(urn) else {
            return false;
        };
        if track.is_locked() {
            return false;
        }
        player.play(track.clone(), Some(vec![track]), None);
        true
    }

    pub fn seek_track(&self, urn: &str, seconds: f64) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let at = seconds.max(0.0);
        let player = &self.0.player;
        let now = player.now();
        let is_this =
            now.track.as_deref() == Some(urn) || player.playing_copy().as_deref() == Some(urn);
        if is_this {
            player.seek(at);
            if !now.playing {
                player.resume();
            }
            return true;
        }
        let Some(track) = self.0.entities.track(urn) else {
            return false;
        };
        if track.is_locked() {
            return false;
        }
        player.play_at(track, at);
        true
    }

    pub async fn play_similar_wave(&self, urn: &str) -> bool {
        let key = ListKey::SimilarWave {
            urn: urn.to_string(),
        };
        let player = &self.0.player;
        let now = player.now();
        let on_wave = now.track.is_some()
            && player.queue().context.is_some_and(|ctx| {
                ctx.kind == QueueContextKind::Similar && ctx.id.as_deref() == Some(urn)
            });
        if on_wave {
            if now.playing {
                player.pause();
            } else {
                player.resume();
            }
            return true;
        }
        self.play(&key, None, false).await
    }

    pub async fn play_artist_wave(&self, artist_id: &str) -> bool {
        let key = ListKey::ArtistWave {
            id: artist_id.to_string(),
        };
        let player = &self.0.player;
        let now = player.now();
        let on_wave = now.track.is_some()
            && player.queue().context.is_some_and(|ctx| {
                ctx.kind == QueueContextKind::ArtistWave && ctx.id.as_deref() == Some(artist_id)
            });
        if on_wave {
            if now.playing {
                player.pause();
            } else {
                player.resume();
            }
            return true;
        }
        self.play(&key, None, false).await
    }

    pub async fn play_artist_years(
        &self,
        artist_id: &str,
        role: ArtistRole,
        start: Option<&str>,
    ) -> bool {
        let key = ListKey::ArtistTracks {
            id: artist_id.to_string(),
            role,
            sort: TracksSort::Recent,
        };
        let tracks: Vec<Track> = self
            .rows_of(&key)
            .await
            .into_iter()
            .map(|(_, track)| track)
            .collect();
        if tracks.is_empty() {
            return false;
        }
        let ordered_urns: Vec<String> = group_tracks_by_year(&tracks)
            .into_iter()
            .flat_map(|bucket| bucket.urns)
            .collect();
        let ordered: Vec<Track> = ordered_urns
            .iter()
            .filter_map(|urn| tracks.iter().find(|t| t.urn == *urn).cloned())
            .collect();
        let at = match start {
            Some(urn) => ordered.iter().position(|t| t.urn == urn),
            None => (!ordered.is_empty()).then_some(0),
        };
        let Some(at) = at else {
            return false;
        };
        let picked = ordered[at].clone();
        self.0.player.play(picked, Some(ordered), None);
        true
    }

    pub async fn play_at(&self, key: &ListKey, query: Option<&str>, index: usize) -> bool {
        let rows = self.filtered_rows(key, query).await;
        if index >= rows.len() {
            return false;
        }
        let filtered = query.is_some_and(|q| !q.trim().is_empty());
        let context = if filtered { None } else { self.context_of(key) };
        let tracks: Vec<Track> = rows.into_iter().map(|(_, track)| track).collect();
        let picked = tracks[index].clone();
        let shuffled = self.0.player.queue().shuffle;
        self.0.player.play(picked, Some(tracks), context);
        if !shuffled && self.0.player.queue().index != Some(index) {
            self.0.player.play_index(index);
        }
        true
    }

    pub async fn toggle_collection_play(
        &self,
        key: &ListKey,
        query: Option<&str>,
        shuffle: bool,
    ) -> bool {
        let rows = self.filtered_rows(key, query).await;
        if rows.is_empty() {
            return false;
        }
        if !shuffle {
            let current = self.0.player.current().map(|t| t.urn.clone());
            if let Some(urn) = current
                && rows.iter().any(|(_, track)| track.urn == urn)
            {
                let player = &self.0.player;
                if player.now().playing {
                    player.pause();
                } else {
                    player.resume();
                }
                return true;
            }
        }
        self.play_filtered(key, query, None, None, shuffle).await
    }

    async fn filtered_rows(&self, key: &ListKey, query: Option<&str>) -> Vec<(String, Track)> {
        let mut rows = self.rows_of(key).await;
        let terms = query.map(query_terms).unwrap_or_default();
        if !terms.is_empty() {
            rows.retain(|(_, track)| track_matches(track, &terms));
        }
        rows
    }
}
