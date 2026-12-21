use std::collections::BTreeMap;

use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::merge::merge_liked_urns;

const LOCAL_PREFIX: &str = "local:tracks:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum CollectionKind {
    Playlist,
    Album,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CollectionMeta {
    pub kind: CollectionKind,
    pub title: String,
    pub author: String,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct OfflineCollection {
    pub kind: CollectionKind,
    pub title: String,
    pub author: String,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    pub scope: String,
    #[serde(alias = "trackUrns")]
    pub track_urns: Vec<String>,
    #[ts(type = "number")]
    #[serde(alias = "savedAt")]
    pub saved_at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Place {
    Top,
    Bottom,
    After { urn: String },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub(crate) struct OfflineIndex {
    #[serde(alias = "likedUrns")]
    pub liked_urns: Vec<String>,
    #[serde(alias = "tracksByUrn")]
    pub tracks_by_urn: BTreeMap<String, Track>,
    #[serde(alias = "updatedAt")]
    pub updated_at: Option<u64>,
    #[serde(alias = "cacheOrder")]
    pub cache_order: Vec<String>,
    pub collections: BTreeMap<String, OfflineCollection>,
    #[serde(alias = "pinnedUrns")]
    pub pinned_urns: Vec<String>,
}

impl OfflineIndex {
    pub(crate) fn remember_tracks(&mut self, tracks: Vec<Track>) {
        for track in tracks {
            if !track.urn.is_empty() && !track.urn.starts_with(LOCAL_PREFIX) {
                self.tracks_by_urn.insert(track.urn.clone(), track);
            }
        }
    }

    pub(crate) fn remember_liked_tracks(
        &mut self,
        tracks: Vec<Track>,
        complete: bool,
        confirmed_empty: bool,
        now: u64,
    ) {
        let urns: Vec<String> = tracks.iter().map(|track| track.urn.clone()).collect();
        for track in tracks {
            if !track.urn.is_empty() {
                self.tracks_by_urn.insert(track.urn.clone(), track);
            }
        }
        self.liked_urns = merge_liked_urns(&self.liked_urns, &urns, complete, confirmed_empty);
        if complete {
            self.updated_at = Some(now);
        }
    }

    pub(crate) fn remember_liked_urn(&mut self, urn: &str, track: Option<Track>) {
        if let Some(track) = track.filter(|track| track.urn == urn) {
            self.tracks_by_urn.insert(urn.to_string(), track);
        }
        self.liked_urns.retain(|liked| liked != urn);
        self.liked_urns.insert(0, urn.to_string());
    }

    pub(crate) fn place_liked_urn(&mut self, urn: &str, place: &Place) {
        if !self.liked_urns.iter().any(|liked| liked == urn) {
            return;
        }
        let mut rest: Vec<String> = self
            .liked_urns
            .iter()
            .filter(|liked| *liked != urn)
            .cloned()
            .collect();
        let at = match place {
            Place::Top => 0,
            Place::Bottom => rest.len(),
            Place::After { urn: after } => match rest.iter().position(|liked| liked == after) {
                Some(found) => found + 1,
                None => return,
            },
        };
        rest.insert(at, urn.to_string());
        self.liked_urns = rest;
    }

    pub(crate) fn forget_liked_urn(&mut self, urn: &str) {
        self.liked_urns.retain(|liked| liked != urn);
    }

    pub(crate) fn remember_pinned(&mut self, urn: &str) {
        if !self.pinned_urns.iter().any(|pinned| pinned == urn) {
            self.pinned_urns.push(urn.to_string());
        }
    }

    pub(crate) fn forget_pinned(&mut self, urn: &str) {
        self.pinned_urns.retain(|pinned| pinned != urn);
    }

    pub(crate) fn is_kept(&self, urn: &str) -> bool {
        self.pinned_urns.iter().any(|pinned| pinned == urn)
            || self
                .collections
                .values()
                .any(|collection| collection.track_urns.iter().any(|item| item == urn))
    }

    pub(crate) fn kept_urns(&self) -> Vec<String> {
        let mut kept: Vec<String> = Vec::new();
        let collected = self
            .collections
            .values()
            .flat_map(|collection| collection.track_urns.iter());
        for urn in self.pinned_urns.iter().chain(collected) {
            if !kept.contains(urn) {
                kept.push(urn.clone());
            }
        }
        kept
    }

    pub(crate) fn remember_collection(
        &mut self,
        scope: &str,
        meta: CollectionMeta,
        tracks: Vec<Track>,
        now: u64,
    ) {
        let urns: Vec<String> = tracks
            .iter()
            .filter(|track| !track.urn.is_empty())
            .map(|track| track.urn.clone())
            .collect();
        for track in tracks {
            if !track.urn.is_empty() {
                self.tracks_by_urn.insert(track.urn.clone(), track);
            }
        }
        self.collections.insert(
            scope.to_string(),
            OfflineCollection {
                kind: meta.kind,
                title: meta.title,
                author: meta.author,
                artwork_url: meta.artwork_url,
                scope: scope.to_string(),
                track_urns: urns,
                saved_at: now,
            },
        );
    }

    pub(crate) fn forget_collection(&mut self, scope: &str) -> Vec<String> {
        let Some(collection) = self.collections.remove(scope) else {
            return Vec::new();
        };
        let kept: Vec<&String> = self
            .liked_urns
            .iter()
            .chain(&self.pinned_urns)
            .chain(
                self.collections
                    .values()
                    .flat_map(|other| other.track_urns.iter()),
            )
            .collect();
        collection
            .track_urns
            .iter()
            .filter(|urn| !kept.contains(urn))
            .cloned()
            .collect()
    }

    pub(crate) fn sorted_collections(&self) -> Vec<OfflineCollection> {
        let mut all: Vec<OfflineCollection> = self.collections.values().cloned().collect();
        all.sort_by(|a, b| {
            b.saved_at
                .cmp(&a.saved_at)
                .then_with(|| a.scope.cmp(&b.scope))
        });
        all
    }

    pub(crate) fn tracks_of(&self, urns: &[String]) -> Vec<Track> {
        urns.iter()
            .filter_map(|urn| self.tracks_by_urn.get(urn).cloned())
            .collect()
    }
}
