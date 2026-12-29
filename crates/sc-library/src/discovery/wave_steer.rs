use std::collections::HashSet;

use sc_api::Call;
use sc_model::Track;
use sc_player::WaveAsk;
use serde::Deserialize;
use serde_json::json;

use super::session::VISIBLE;
use crate::keys::ListKey;
use crate::library::{Library, lock};

const FILL_PAGES: usize = 4;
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
        wave: Vec<Track>,
        cursor: Option<String>,
    ) -> (Vec<Track>, String) {
        let fallback = cursor.clone().unwrap_or_default();
        let initial = wave.clone();
        let picks = tokio::time::timeout(
            std::time::Duration::from_secs(18),
            self.fill_excluding(key, wave, cursor, &[]),
        )
        .await;
        picks.unwrap_or_else(|_| {
            (
                self.0
                    .player
                    .wave_picks(initial, &[], matches!(key, ListKey::ArtistWave { .. })),
                fallback,
            )
        })
    }

    pub(super) async fn fill_excluding(
        &self,
        key: &ListKey,
        mut wave: Vec<Track>,
        cursor: Option<String>,
        queued: &[std::sync::Arc<Track>],
    ) -> (Vec<Track>, String) {
        let Some(seed) = key.wave_seed() else {
            return (wave, String::new());
        };
        let artist = matches!(seed, sc_player::WaveSeed::Artist(_));
        let mut cursor = cursor.unwrap_or_default();
        let seeds = if *key == ListKey::HomeWave {
            self.wave_anchors()
        } else {
            Vec::new()
        };
        let mut visited = HashSet::new();
        let mut picks = self.0.player.wave_picks(wave.clone(), queued, artist);
        for _ in 0..FILL_PAGES {
            if picks.len() >= VISIBLE || !visited.insert(cursor.clone()) {
                break;
            }
            let ask = WaveAsk {
                seed: seed.clone(),
                cursor: (!cursor.is_empty()).then(|| cursor.clone()),
                limit: batch_of(key),
                moments: false,
            };
            let Ok(batch) = self.0.player.try_wave(ask).await else {
                return (picks, cursor);
            };
            wave.extend(batch.tracks);
            picks = self.0.player.wave_picks(wave.clone(), queued, artist);
            if batch.cursor.is_empty() {
                break;
            }
            cursor = batch.cursor;
        }
        if picks.is_empty() && !seeds.is_empty() {
            let index = (queued.len() / VISIBLE) % seeds.len();
            for id in seeds.iter().cycle().skip(index).take(2.min(seeds.len())) {
                let ask = WaveAsk {
                    seed: sc_player::WaveSeed::Track(id.clone()),
                    cursor: None,
                    limit: HOME_BATCH,
                    moments: false,
                };
                let Ok(batch) = self.0.player.try_wave(ask).await else {
                    break;
                };
                picks = self.0.player.wave_picks(batch.tracks, queued, false);
                if !picks.is_empty() {
                    break;
                }
            }
        }
        (picks, cursor)
    }

    pub(super) async fn steer(
        &self,
        key: ListKey,
        refill: Option<u64>,
        mut generation: tokio::sync::watch::Receiver<u64>,
    ) {
        let (cursor, negatives, positives) = {
            let waves = lock(&self.0.waves);
            let Some(session) = waves.sessions.get(&key) else {
                return;
            };
            if generation.has_changed().unwrap_or(true) {
                return;
            }
            (session.cursor.clone(), session.negatives, session.positives)
        };
        let request = async {
            let mut next = cursor.clone();
            let mut acknowledged = false;
            if !cursor.is_empty() {
                let body = json!({"cursor":cursor,"negatives":negatives,"positives":positives});
                let call = Call::post("/recommendations/wave/feedback")
                    .json(&body)
                    .quiet();
                match tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    self.0.api.call::<Steered>(call),
                )
                .await
                {
                    Ok(Ok(response)) => {
                        acknowledged = true;
                        next = response.cursor.filter(|c| !c.is_empty()).unwrap_or(next);
                    }
                    _ => tracing::debug!("[Library] wave feedback unavailable"),
                }
            }
            let (fresh, next) = if refill.is_some() {
                let queued = self.0.player.tracks();
                self.fill_excluding(&key, Vec::new(), Some(next), &queued)
                    .await
            } else {
                (Vec::new(), next)
            };
            (fresh, next, acknowledged)
        };
        let result = tokio::select! {
            biased;
            _=generation.changed()=>return,
            result=tokio::time::timeout(std::time::Duration::from_secs(18),request)=>result,
        };
        let retry = {
            let mut waves = lock(&self.0.waves);
            let Some(session) = waves.sessions.get_mut(&key) else {
                return;
            };
            if generation.has_changed().unwrap_or(true) {
                return;
            }
            session.fetching = false;
            if let Ok((fresh, next, acknowledged)) = result {
                if session.cursor != cursor {
                    return;
                }
                if acknowledged {
                    session.negatives = session.negatives.saturating_sub(negatives);
                    session.positives = session.positives.saturating_sub(positives);
                }
                if let Some(revision) = refill {
                    if !session.latched {
                        return;
                    }
                    let urns: Vec<_> = fresh.iter().map(|t| t.urn.clone()).collect();
                    if self.0.player.append_wave_if_current(revision, fresh) {
                        session.owned.extend(urns);
                        session.cursor = next;
                    } else if self.0.player.queue_revision() != revision {
                        session.last = None;
                    }
                } else {
                    session.cursor = next;
                }
            } else {
                if let Some(revision) = refill {
                    self.0.player.append_wave_if_current(revision, Vec::new());
                }
                tracing::debug!("[Library] wave refill deadline");
            }
            session.latched && session.last.is_none()
        };
        if retry {
            self.wave_tick();
        }
    }

    pub(super) fn show_tail(&self, key: &ListKey, tail: Vec<String>) {
        let missing: HashSet<_> = tail
            .iter()
            .filter(|urn| self.0.entities.track(urn).is_none())
            .collect();
        if !missing.is_empty() {
            for track in self.0.player.tracks() {
                if missing.contains(&track.urn) {
                    self.0.entities.put_track(&track);
                }
            }
        }
        self.patch_list(key, |query| {
            let changed = query.items != tail;
            if let Some(crate::pages::PageData::Clusters { clusters, .. }) = &mut query.page
                && let Some(cluster) = clusters
                    .iter_mut()
                    .find(|c| c.id == crate::pages::ClusterId::Wave)
            {
                cluster.tracks.clone_from(&tail);
            }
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
