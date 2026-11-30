use sc_model::{Track, track_id};
use sc_player::{QueueContext, QueueContextKind};
use serde_json::json;

use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::PageData;

struct Stub<'a> {
    urn: &'a str,
    title: &'a str,
    artist: &'a str,
    artist_urn: Option<&'a str>,
    artwork: Option<&'a str>,
    duration: u64,
}

impl Library {
    pub async fn play(&self, key: &ListKey, start: Option<&str>, shuffle: bool) -> bool {
        let mut rows = self.list_tracks(key);
        if rows.is_empty() && *key == ListKey::Likes {
            match self.all_liked().await {
                Ok(liked) => {
                    rows = liked
                        .tracks
                        .iter()
                        .map(|track| (track.urn.clone(), track.clone()))
                        .collect();
                }
                Err(error) => tracing::warn!("[Library] liked tracks failed: {error}"),
            }
        }
        let at = match start {
            Some(id) => rows
                .iter()
                .position(|(row, track)| row == id || track.urn == id),
            None if shuffle && !rows.is_empty() => Some(fastrand::usize(..rows.len())),
            None => (!rows.is_empty()).then_some(0),
        };
        let Some(at) = at else {
            return false;
        };
        let tracks: Vec<Track> = rows.into_iter().map(|(_, track)| track).collect();
        let player = &self.0.player;
        if shuffle {
            player.set_shuffle(true);
        }
        let context = context_of(key);
        if crate::discovery::play::wave_context(key).is_some() {
            self.latch_session(key);
        }
        player.play(tracks[at].clone(), Some(tracks), context);
        true
    }

    fn list_tracks(&self, key: &ListKey) -> Vec<(String, Track)> {
        let (items, page) = self
            .queries()
            .map
            .get(key)
            .map(|query| (query.items.clone(), query.page.clone()))
            .unwrap_or_default();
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

fn context_of(key: &ListKey) -> Option<QueueContext> {
    let (kind, id) = match key {
        ListKey::Likes => (QueueContextKind::Likes, None),
        ListKey::Superlikes => (QueueContextKind::Superlikes, None),
        ListKey::PlaylistTracks { urn } => (QueueContextKind::Playlist, Some(urn.clone())),
        _ => return crate::discovery::play::wave_context(key),
    };
    Some(QueueContext { kind, id })
}
