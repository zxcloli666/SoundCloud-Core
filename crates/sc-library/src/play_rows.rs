use sc_model::{Track, track_id};
use serde_json::json;

use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::PageData;
use crate::sort::sort_urns;

struct Stub<'a> {
    urn: &'a str,
    title: &'a str,
    artist: &'a str,
    artist_urn: Option<&'a str>,
    artwork: Option<&'a str>,
    duration: u64,
}

impl Library {
    pub(super) fn list_tracks(&self, key: &ListKey) -> Vec<(String, Track)> {
        let (mut items, page) = self
            .queries()
            .map
            .get(key)
            .map(|query| (query.items.clone(), query.page.clone()))
            .unwrap_or_default();
        sort_urns(&mut items, self.sort_for(key), &self.0.entities);
        match (key, page) {
            (ListKey::History, _) => items
                .iter()
                .filter_map(|id| {
                    let entry = self.0.entities.history.get(id)?;
                    let track = self.known_or(&Stub {
                        urn: &entry.track_urn,
                        title: &entry.title,
                        artist: &entry.artist_name,
                        artist_urn: entry.artist_urn.as_deref(),
                        artwork: entry.artwork_url.as_deref(),
                        duration: entry.duration,
                    })?;
                    Some((id.clone(), track))
                })
                .collect(),
            (ListKey::Stats { .. }, Some(PageData::Stats { stats })) => stats
                .top_tracks
                .iter()
                .filter_map(|top| {
                    let track = self.known_or(&Stub {
                        urn: &top.track_urn,
                        title: &top.title,
                        artist: &top.artist_name,
                        artist_urn: top.artist_urn.as_deref(),
                        artwork: top.artwork_url.as_deref(),
                        duration: top.duration,
                    })?;
                    Some((top.track_urn.clone(), track))
                })
                .collect(),
            _ => items
                .iter()
                .filter_map(|urn| Some((urn.clone(), self.0.entities.track(urn)?)))
                .collect(),
        }
    }

    fn known_or(&self, stub: &Stub) -> Option<Track> {
        if let Some(track) = self.0.entities.track(stub.urn) {
            return Some(track);
        }
        let id = track_id(stub.urn)
            .and_then(|id| id.parse::<i64>().ok())
            .unwrap_or_default();
        let value = json!({
            "id": id,
            "urn": stub.urn,
            "title": stub.title,
            "duration": stub.duration,
            "artwork_url": stub.artwork,
            "user": {
                "id": 0,
                "urn": stub.artist_urn.unwrap_or_default(),
                "username": stub.artist,
            },
        });
        serde_json::from_value(value).ok()
    }
}
