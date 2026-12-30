use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::entities::Entities;
use crate::filters::Matcher;
use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::pages::{PageData, WaveTrouble};
use crate::query::Query;
use crate::view::ListView;

pub(crate) struct Keep {
    matcher: Arc<Matcher>,
    excluded: Option<HashMap<String, bool>>,
    likes: bool,
}

impl Library {
    pub(crate) fn feed_filter(&self, key: &ListKey) -> Option<Keep> {
        if !key.feed() {
            return None;
        }
        let hide_liked = key.tasteful()
            && self
                .0
                .settings
                .read(|settings| settings.soundwave_hide_liked);
        let excluded = key.tasteful().then(|| {
            self.marks()
                .flags
                .iter()
                .filter(|(_, flags)| {
                    flags.disliked || (hide_liked && (flags.liked || flags.superliked))
                })
                .map(|(urn, flags)| (urn.clone(), hide_liked && !flags.disliked))
                .collect()
        });
        let likes = self
            .0
            .auth
            .session()
            .user
            .and_then(|user| user.user.public_favorites_count)
            .is_some_and(|count| count > 0);
        Some(Keep {
            matcher: lock(&self.0.matcher).clone(),
            excluded,
            likes,
        })
    }

    pub(crate) fn republish_feeds(&self) {
        let keys: Vec<ListKey> = self
            .queries()
            .map
            .keys()
            .filter(|key| key.feed())
            .cloned()
            .collect();
        for key in keys {
            self.publish(&key);
        }
    }
}

impl Keep {
    pub(crate) fn keeps(&self, urn: &str, entities: &Entities) -> bool {
        if self
            .excluded
            .as_ref()
            .is_some_and(|excluded| excluded.contains_key(urn))
        {
            return false;
        }
        entities
            .track(urn)
            .is_none_or(|track| !self.matcher.hides(&track))
    }

    pub(crate) fn apply(&self, view: &mut ListView, query: &Query, entities: &Entities) {
        view.items.retain(|urn| self.keeps(urn, entities));
        let Some(PageData::Clusters { clusters, .. }) = &mut view.page else {
            return;
        };
        let mut ids = clusters
            .iter()
            .flat_map(|cluster| &cluster.tracks)
            .peekable();
        let all_liked = ids.peek().is_some()
            && self
                .excluded
                .as_ref()
                .is_some_and(|excluded| ids.all(|id| excluded.get(id) == Some(&true)));
        for cluster in clusters.iter_mut() {
            cluster.tracks.retain(|urn| self.keeps(urn, entities));
            let tracks: HashSet<&String> = cluster.tracks.iter().collect();
            cluster
                .neighbors
                .retain(|neighbor| tracks.contains(&neighbor.track_urn));
        }
        clusters.retain(|cluster| !cluster.tracks.is_empty());
        let trouble = match () {
            _ if !clusters.is_empty() || query.loaded_at.is_none() => None,
            _ if query.error.is_some() => Some(WaveTrouble::Error),
            _ if all_liked => Some(WaveTrouble::AllLiked),
            _ if self.likes => Some(WaveTrouble::Building),
            _ => Some(WaveTrouble::Cold),
        };
        if let Some(PageData::Clusters { trouble: slot, .. }) = &mut view.page {
            *slot = trouble;
        }
    }
}
