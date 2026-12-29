mod tick;
use std::collections::{HashMap, HashSet};

use sc_api::Call;
use sc_player::{TasteKind, TasteNote};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::watch;
use ts_rs::TS;

use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::pages::ClusterId;

pub(super) const VISIBLE: usize = 5;

const LATE_SKIP_SHARE: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ClusterFeedback {
    Click,
    Complete,
}

#[derive(Default)]
pub(crate) struct Waves {
    pub(super) sessions: HashMap<ListKey, Session>,
    clusters: HashMap<String, ClusterId>,
}

pub(super) struct Session {
    pub(super) generation: watch::Sender<u64>,
    pub(super) owned: HashSet<String>,
    decided: HashMap<String, bool>,
    pub(super) negatives: u32,
    pub(super) positives: u32,
    pub(super) cursor: String,
    pub(super) latched: bool,
    pub(super) refresh: Option<(Vec<String>, String)>,
    pub(super) recent: std::collections::VecDeque<String>,
    pub(super) fetching: bool,
    pub(super) last: Option<Snapshot>,
}

impl Session {
    fn new() -> Self {
        Self {
            generation: watch::Sender::new(0),
            owned: HashSet::new(),
            decided: HashMap::new(),
            negatives: 0,
            positives: 0,
            cursor: String::new(),
            latched: false,
            refresh: None,
            recent: Default::default(),
            fetching: false,
            last: None,
        }
    }

    fn remember(&mut self, tracks: &[String]) {
        for id in tracks {
            self.recent.push_front(id.clone());
        }
        self.recent.truncate(100);
    }
    fn invalidate(&mut self) {
        self.generation.send_modify(|g| *g = g.wrapping_add(1));
        self.fetching = false;
        self.last = None;
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Snapshot {
    revision: u64,
    track: Option<String>,
    index: Option<usize>,
    len: usize,
    playing: bool,
    playable: bool,
}

impl Library {
    pub(crate) fn start_session(&self, key: &ListKey, wave: &[String], cursor: String) {
        let Some(_) = key.wave_seed() else {
            return;
        };
        let mut waves = lock(&self.0.waves);
        let session = waves
            .sessions
            .entry(key.clone())
            .or_insert_with(Session::new);
        session.remember(wave);
        if session.latched {
            session.refresh = Some((wave.to_vec(), cursor));
            return;
        }
        session.invalidate();
        session.owned = wave.iter().cloned().collect();
        session.refresh = None;
        session.decided.clear();
        session.negatives = 0;
        session.positives = 0;
        session.cursor = cursor;
    }

    pub(super) fn extend_session(&self, key: &ListKey, wave: &[String], cursor: Option<&str>) {
        let mut waves = lock(&self.0.waves);
        let Some(session) = waves.sessions.get_mut(key) else {
            return;
        };
        session.owned.extend(wave.iter().cloned());
        if let Some(cursor) = cursor.filter(|c| !c.is_empty()) {
            session.cursor = cursor.to_owned();
        }
    }

    pub(super) fn flush_session_feedback(&self, matching: impl Fn(&ListKey) -> bool) {
        let mut keys = Vec::new();
        {
            let mut waves = lock(&self.0.waves);
            for (key, session) in waves.sessions.iter_mut() {
                if !matching(key)
                    || session.fetching
                    || session.cursor.is_empty()
                    || (session.negatives == 0 && session.positives == 0)
                {
                    continue;
                }
                session.fetching = true;
                keys.push((key.clone(), session.generation.subscribe()));
            }
        }
        for (key, generation) in keys {
            let library = self.clone();
            self.0
                .runtime
                .spawn(async move { library.steer(key, None, generation).await });
        }
    }

    pub(crate) fn accept_home_refresh(&self, tracks: &[String], cursor: &str) {
        let mut waves = lock(&self.0.waves);
        if let Some(session) = waves.sessions.get_mut(&ListKey::HomeWave) {
            session.remember(tracks);
            session.refresh = Some((tracks.to_vec(), cursor.to_owned()));
        }
    }

    pub(crate) fn latch_session(&self, key: &ListKey) {
        for (other, session) in &mut lock(&self.0.waves).sessions {
            if other == key || session.latched {
                session.invalidate();
                session.latched = other == key;
                if session.latched
                    && let Some((tracks, cursor)) = session.refresh.take()
                {
                    session.cursor = cursor;
                    session.owned = tracks.into_iter().collect();
                    session.decided.clear();
                    session.negatives = 0;
                    session.positives = 0;
                }
            }
        }
    }

    pub(crate) fn forget_waves(&self) {
        *lock(&self.0.waves) = Waves::default();
        self.0.player.reset_wave_profile();
    }

    pub fn cluster_feedback(&self, cluster: ClusterId, urn: Option<&str>, kind: ClusterFeedback) {
        if let Some(urn) = urn {
            let mut waves = lock(&self.0.waves);
            if waves.clusters.len() >= 256 {
                waves.clusters.clear();
            }
            waves.clusters.insert(urn.to_string(), cluster);
        }
        let body = json!({ "clusterId": cluster.wire(), "type": kind });
        self.0
            .player
            .send_taste(Call::post("/recommendations/feedback").json(&body).quiet());
    }

    pub(crate) fn invalidate_wave(&self) {
        let active = {
            let mut waves = lock(&self.0.waves);
            if let Some(session) = waves.sessions.get_mut(&ListKey::HomeWave) {
                session.invalidate();
                session.latched
            } else {
                false
            }
        };
        if active {
            self.wave_anchors();
            self.0.player.rerank_home_wave();
            self.wave_tick();
        }
    }

    pub(crate) fn note_outcome(&self, note: &TasteNote) {
        let negative = note.kind == TasteKind::Dislike
            || (note.kind == TasteKind::Skip && note.share.unwrap_or(0.0) < LATE_SKIP_SHARE);
        let positive = matches!(
            note.kind,
            TasteKind::FullPlay | TasteKind::Like | TasteKind::Superlike
        );
        let cluster = {
            let mut waves = lock(&self.0.waves);
            if negative || positive {
                for (key, session) in &mut waves.sessions {
                    let explicit_home = *key == ListKey::HomeWave
                        && matches!(
                            note.kind,
                            TasteKind::Like | TasteKind::Superlike | TasteKind::Dislike
                        );
                    if (!session.latched
                        && !explicit_home
                        && !matches!(key, ListKey::Moments { .. }))
                        || !session.owned.contains(&note.urn)
                        || session.decided.get(&note.urn) == Some(&positive)
                    {
                        continue;
                    }
                    session.decided.insert(note.urn.clone(), positive);
                    if positive {
                        session.positives += 1;
                    } else {
                        session.negatives += 1;
                    }
                }
            }
            waves.clusters.get(&note.urn).copied()
        };
        if negative || positive {
            self.invalidate_wave();
        }
        if let (TasteKind::FullPlay, Some(cluster)) = (note.kind, cluster) {
            self.cluster_feedback(cluster, None, ClusterFeedback::Complete);
        }
        if matches!(
            note.kind,
            TasteKind::Like | TasteKind::Superlike | TasteKind::Dislike
        ) {
            self.republish_feeds();
        }
    }
}

impl Waves {
    pub(crate) fn sweep(&mut self, live: &HashMap<ListKey, crate::query::Query>) {
        self.sessions
            .retain(|key, session| session.latched || live.contains_key(key));
    }
}

#[cfg(test)]
mod tests;
