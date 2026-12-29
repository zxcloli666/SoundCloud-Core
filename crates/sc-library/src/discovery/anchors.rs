use crate::keys::ListKey;
use crate::library::Library;
use std::collections::HashSet;

impl Library {
    pub(super) fn wave_anchors(&self) -> Vec<String> {
        let (supers, likes, history) = {
            let queries = self.queries();
            let first = |key, limit| {
                queries
                    .map
                    .get(&key)
                    .into_iter()
                    .flat_map(|q| q.items.iter())
                    .take(limit)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            (
                first(ListKey::Superlikes, 12),
                first(ListKey::Likes, 48),
                first(ListKey::History, 80),
            )
        };
        let mut seen = HashSet::new();
        let mut anchors = Vec::new();
        let mut seeds = Vec::new();
        let mut blocked = HashSet::new();
        let mut artists = HashSet::new();
        for (weight, id) in likes
            .iter()
            .enumerate()
            .map(|(i, id)| (if i < 12 { 7 } else { 3 }, id))
            .chain(supers.iter().map(|id| (12, id)))
        {
            let reaction = self.reaction(id);
            if reaction.disliked || !seen.insert(id.clone()) {
                continue;
            }
            if let Some(track) = self.0.entities.track(id) {
                if artists.insert(track.user.urn.clone()) {
                    seeds.push(id.clone());
                }
                anchors.push((track, if reaction.superliked { 12 } else { weight }));
            }
        }
        let cold = anchors.is_empty();
        let hide_listened = self.0.settings.read(|s| s.soundwave_hide_listened);
        for (i, id) in history.iter().enumerate() {
            let Some(entry) = self.0.entities.history.get(id) else {
                continue;
            };
            let urn = &entry.track_urn;
            if i < 32 || hide_listened {
                blocked.insert(sc_model::canonical_track_urn(urn).unwrap_or_else(|| urn.clone()));
            }
            if cold
                && i < 12
                && !self.reaction(urn).disliked
                && seen.insert(urn.clone())
                && let Some(canonical) = sc_model::canonical_track_urn(urn)
            {
                if entry
                    .artist_urn
                    .as_ref()
                    .is_none_or(|artist| artists.insert(artist.clone()))
                {
                    seeds.push(canonical);
                }
                if let Some(track) = self.0.entities.track(urn) {
                    anchors.push((track, 2));
                }
            }
        }
        self.0.player.seed_wave(anchors, blocked);
        seeds
    }
}
