use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sc_model::Track;
use sc_player::LikesFeed;

use crate::library::Library;
use crate::pages::PageData;

impl Library {
    pub(crate) fn feed_all_likes(&self) {
        let weak = self.weak();
        let feed: LikesFeed = Arc::new(move || {
            let weak = weak.clone();
            Box::pin(async move {
                let Some(inner) = weak.upgrade() else {
                    return Ok(Vec::new());
                };
                let liked = Library(inner).all_liked().await?;
                Ok(liked.tracks.to_vec())
            })
        });
        self.0.player.set_all_likes(Some(feed));
    }

    pub(crate) fn hold_player_tracks(&self) {
        let player = &self.0.player;
        let mut live: HashMap<String, Arc<Track>> = HashMap::new();
        for track in player.tracks().into_iter().chain(player.current()) {
            live.entry(track.urn.clone()).or_insert(track);
        }
        let (changed, left) = {
            let mut held = self.held();
            let changed: Vec<Arc<Track>> = live
                .values()
                .filter(|track| {
                    held.get(&track.urn)
                        .is_none_or(|known| !Arc::ptr_eq(known, track))
                })
                .cloned()
                .collect();
            let left: Vec<String> = held
                .keys()
                .filter(|urn| !live.contains_key(*urn))
                .cloned()
                .collect();
            *held = live;
            (changed, left)
        };
        let stale: Vec<Track> = changed
            .iter()
            .filter_map(|track| {
                let entity = self.0.entities.put_track(track);
                (entity != **track).then_some(entity)
            })
            .collect();
        if !left.is_empty() {
            self.0.entities.release(&left, &self.referenced());
        }
        if !stale.is_empty() {
            player.replace_tracks(stale);
        }
    }

    pub(crate) fn referenced(&self) -> HashSet<String> {
        let mut live: HashSet<String> = self
            .queries()
            .map
            .values()
            .flat_map(|query| {
                let shown = query.page.as_ref().map(PageData::urns).unwrap_or_default();
                query.items.iter().cloned().chain(shown)
            })
            .collect();
        live.extend(self.held().keys().cloned());
        live.extend(self.me());
        live
    }
}
