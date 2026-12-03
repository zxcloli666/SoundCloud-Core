use sc_model::Track;

use crate::discovery::filter::{query_terms, track_matches};
use crate::keys::ListKey;
use crate::library::Library;

impl Library {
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
