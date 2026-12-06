use std::collections::HashSet;

use sc_api::Call;
use sc_model::Track;
use sc_player::WaveAsk;
use serde::Deserialize;
use serde_json::json;

use super::session::VISIBLE;
use crate::keys::ListKey;
use crate::library::{Library, lock};

const FILL_PAGES: usize = 8;
const HOME_BATCH: usize = 20;
const BATCH: usize = 10;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Steered {
    cursor: Option<String>,
}

impl Library {
    pub(super) async fn fill_wave(
        &self,
        key: &ListKey,
        mut wave: Vec<Track>,
        cursor: Option<String>,
    ) -> (Vec<Track>, String) {
        let mut cursor = cursor.unwrap_or_default();
        let Some(seed) = key.wave_seed() else {
            return (wave, cursor);
        };
        let mut pages = 0;
        while wave.len() < VISIBLE && pages < FILL_PAGES {
            pages += 1;
            let ask = WaveAsk {
                seed: seed.clone(),
                cursor: (!cursor.is_empty()).then(|| cursor.clone()),
                limit: batch_of(key),
                moments: false,
            };
            let batch = self.0.player.wave(ask).await;
            let known: HashSet<String> = wave.iter().map(|track| track.urn.clone()).collect();
            wave.extend(
                batch
                    .tracks
                    .into_iter()
                    .filter(|track| !known.contains(&track.urn)),
            );
            if batch.cursor.is_empty() || batch.cursor == cursor {
                break;
            }
            cursor = batch.cursor;
        }
        (wave, cursor)
    }

    pub(super) async fn steer(&self, key: ListKey, refill: bool) {
        let ask = {
            let mut waves = lock(&self.0.waves);
            let Some(session) = waves.sessions.get_mut(&key) else {
                return;
            };
            let tally = (session.negatives, session.positives);
            session.negatives = 0;
            session.positives = 0;
            (session.cursor.clone(), tally, session.seed.clone())
        };
        let (cursor, (negatives, positives), seed) = ask;
        let mut next = cursor.clone();
        if !cursor.is_empty() {
            let body = json!({ "cursor": cursor, "negatives": negatives, "positives": positives });
            let call = Call::post("/recommendations/wave/feedback")
                .json(&body)
                .quiet();
            match self.0.api.call::<Steered>(call).await {
                Ok(steered) => {
                    next = steered
                        .cursor
                        .filter(|cursor| !cursor.is_empty())
                        .unwrap_or(next)
                }
                Err(error) => tracing::debug!("[Library] wave feedback failed: {error}"),
            }
        }
        if refill {
            let ask = WaveAsk {
                seed,
                cursor: (!next.is_empty()).then(|| next.clone()),
                limit: batch_of(&key),
                moments: false,
            };
            let batch = self.0.player.wave(ask).await;
            if !batch.cursor.is_empty() {
                next = batch.cursor.clone();
            }
            let queued: HashSet<String> = self.0.player.queue().tracks.into_iter().collect();
            let fresh: Vec<Track> = batch
                .tracks
                .into_iter()
                .filter(|track| !queued.contains(&track.urn))
                .collect();
            if let Some(session) = lock(&self.0.waves).sessions.get_mut(&key) {
                session
                    .owned
                    .extend(fresh.iter().map(|track| track.urn.clone()));
            }
            if !fresh.is_empty() {
                self.0.player.add(fresh, None);
            }
        }
        if let Some(session) = lock(&self.0.waves).sessions.get_mut(&key) {
            session.cursor = next;
            session.fetching = false;
        }
    }

    pub(super) fn show_tail(&self, key: &ListKey, tail: Vec<String>) {
        for urn in &tail {
            if self.0.entities.track(urn).is_none()
                && let Some(track) = self
                    .0
                    .player
                    .tracks()
                    .into_iter()
                    .find(|track| track.urn == *urn)
            {
                self.0.entities.put_track(&track);
            }
        }
        self.patch_list(key, |query| {
            let changed = query.items != tail;
            query.items = tail;
            changed
        });
    }
}

fn batch_of(key: &ListKey) -> usize {
    match key {
        ListKey::HomeWave => HOME_BATCH,
        _ => BATCH,
    }
}
