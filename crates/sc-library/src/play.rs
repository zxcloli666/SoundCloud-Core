#[path = "play_collection.rs"]
mod collection;

use std::collections::HashSet;

use sc_model::{Track, TrackAvailability, track_id};
use sc_player::{QueueContext, QueueContextKind};
use sc_settings::{SearchPlayback, TrackSort};
use serde_json::json;
use tokio::time::Instant;

use crate::discovery::filter::{genre_matches, query_terms, track_matches};
use crate::keys::ListKey;
use crate::kinds::SearchMode;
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
    pub async fn play(&self, key: &ListKey, start: Option<&str>, shuffle: bool) -> bool {
        self.play_filtered(key, None, None, start, shuffle).await
    }

    pub async fn play_filtered(
        &self,
        key: &ListKey,
        query: Option<&str>,
        genre: Option<&str>,
        start: Option<&str>,
        shuffle: bool,
    ) -> bool {
        self.play_with(key, query, genre, start, shuffle, false)
            .await
    }

    pub async fn play_ordered(&self, key: &ListKey, genre: Option<&str>) -> bool {
        self.play_with(key, None, genre, None, false, true).await
    }

    async fn play_with(
        &self,
        key: &ListKey,
        query: Option<&str>,
        genre: Option<&str>,
        start: Option<&str>,
        shuffle: bool,
        clear_shuffle: bool,
    ) -> bool {
        let mut rows = self.rows_of(key).await;
        let genre_val = genre.map(str::trim).filter(|g| !g.is_empty());
        if let Some(want) = genre_val {
            rows.retain(|(_, track)| genre_matches(track.genre.as_deref(), want));
        }
        let terms = query.map(query_terms).unwrap_or_default();
        if !terms.is_empty() {
            rows.retain(|(_, track)| track_matches(track, &terms));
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
        let Some(picked) = tracks.get(at).cloned() else {
            return false;
        };
        let player = &self.0.player;
        if shuffle {
            player.set_shuffle(true);
        } else if clear_shuffle {
            player.set_shuffle(false);
        }
        if *key == ListKey::Dislikes && start.is_some() {
            player.play(picked.clone(), Some(vec![picked]), None);
            return true;
        }
        if self.search_similar(key) {
            let context = Some(QueueContext {
                kind: QueueContextKind::Similar,
                id: None,
            });
            player.play(picked.clone(), Some(vec![picked]), context);
            return true;
        }
        let filtered = genre_val.is_some() || !terms.is_empty();
        let context = if filtered { None } else { self.context_of(key) };
        if !filtered && crate::discovery::play::wave_context(key).is_some() {
            self.latch_session(key);
        }
        if *key == ListKey::DiscoverFeed && start.is_some() && !shuffle {
            player.play_shelf(picked, tracks, context);
        } else {
            player.play(picked, Some(tracks), context);
        }
        true
    }

    pub async fn play_history_shelf(&self, start: &str) -> bool {
        let mut seen = HashSet::new();
        let tracks: Vec<Track> = self
            .rows_of(&ListKey::History)
            .await
            .into_iter()
            .map(|(_, track)| track)
            .filter(|track| seen.insert(track.urn.clone()))
            .collect();
        let Some(first) = tracks.iter().find(|track| track.urn == start).cloned() else {
            return false;
        };
        self.0.player.play(first, Some(tracks), None);
        true
    }

    pub(crate) async fn rows_of(&self, key: &ListKey) -> Vec<(String, Track)> {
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
        } else if rows.is_empty() {
            rows = self.opened_tracks(key).await;
        }
        if matches!(
            key,
            ListKey::Album { .. }
                | ListKey::ArtistTracks { .. }
                | ListKey::ArtistCovers { .. }
                | ListKey::ArtistSnippets { .. }
        ) {
            rows.retain(|(_, track)| !wanted(track));
        }
        rows
    }

    async fn opened_tracks(&self, key: &ListKey) -> Vec<(String, Track)> {
        if !self.0.auth.logged_in() {
            return Vec::new();
        }
        let key = key.clone().normal();
        self.open(key.clone());
        let ready = self.first_page(&key).await;
        self.close(&key);
        if ready {
            self.list_tracks(&key)
        } else {
            tracing::warn!(list = %key.id(), "[Library] the first page did not come, nothing to play");
            Vec::new()
        }
    }

    pub(crate) async fn first_page(&self, key: &ListKey) -> bool {
        let deadline = Instant::now() + self.0.timing.play_wait;
        loop {
            let landed = self.0.landed.notified();
            tokio::pin!(landed);
            landed.as_mut().enable();
            let state = self.queries().map.get(key).map(|query| {
                (
                    query.loaded_at.is_some(),
                    query.error.is_some() && query.run.is_none(),
                )
            });
            match state {
                Some((true, _)) => return true,
                Some((false, true)) | None => return false,
                Some((false, false)) => {}
            }
            if tokio::time::timeout_at(deadline, landed).await.is_err() {
                return false;
            }
        }
    }

    fn search_similar(&self, key: &ListKey) -> bool {
        let eligible = matches!(
            key,
            ListKey::SearchTracks {
                mode: SearchMode::Catalog | SearchMode::Soundcloud,
                user: None,
                ..
            } | ListKey::SearchLyrics { .. }
        );
        eligible
            && self
                .0
                .settings
                .read(|settings| settings.search_playback == SearchPlayback::Similar)
    }

    pub(crate) fn context_of(&self, key: &ListKey) -> Option<QueueContext> {
        let sorted = self.sort_for(key) != TrackSort::Default;
        let (kind, id) = match key {
            ListKey::Likes if !sorted => (QueueContextKind::Likes, None),
            ListKey::Superlikes => (QueueContextKind::Superlikes, None),
            ListKey::PlaylistTracks { urn } if !sorted => {
                (QueueContextKind::Playlist, Some(urn.clone()))
            }
            ListKey::Album { id } => (QueueContextKind::Album, Some(id.clone())),
            _ => return crate::discovery::play::wave_context(key),
        };
        Some(QueueContext { kind, id })
    }

    fn list_tracks(&self, key: &ListKey) -> Vec<(String, Track)> {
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

fn wanted(track: &Track) -> bool {
    track
        .enrichment
        .as_ref()
        .and_then(|enrichment| enrichment.availability)
        == Some(TrackAvailability::Wanted)
}
