use std::collections::{HashMap, HashSet};

use sc_api::Call;
use sc_player::{TasteKind, TasteNote, WaveSeed};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::pages::ClusterId;

pub(super) const VISIBLE: usize = 5;
const MIN_TAIL: usize = 4;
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
    pub(super) seed: WaveSeed,
    pub(super) owned: HashSet<String>,
    decided: HashMap<String, bool>,
    pub(super) negatives: u32,
    pub(super) positives: u32,
    pub(super) cursor: String,
    latched: bool,
    pub(super) fetching: bool,
    last: Option<Snapshot>,
}

#[derive(Clone, PartialEq)]
struct Snapshot {
    track: Option<String>,
    index: Option<usize>,
    len: usize,
    playing: bool,
}

impl Library {
    pub(super) fn start_session(&self, key: &ListKey, wave: &[String], cursor: String) {
        let Some(seed) = key.wave_seed() else {
            return;
        };
        let mut waves = lock(&self.0.waves);
        let session = waves
            .sessions
            .entry(key.clone())
            .or_insert_with(|| Session {
                seed,
                owned: HashSet::new(),
                decided: HashMap::new(),
                negatives: 0,
                positives: 0,
                cursor: String::new(),
                latched: false,
                fetching: false,
                last: None,
            });
        session.owned.extend(wave.iter().cloned());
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
                keys.push(key.clone());
            }
        }
        for key in keys {
            let library = self.clone();
            self.0
                .runtime
                .spawn(async move { library.steer(key, false).await });
        }
    }

    pub(crate) fn latch_session(&self, key: &ListKey) {
        if let Some(session) = lock(&self.0.waves).sessions.get_mut(key) {
            session.latched = true;
        }
    }

    pub(crate) fn drop_sessions(&self, keep: impl Fn(&ListKey) -> bool) {
        lock(&self.0.waves).sessions.retain(|key, _| keep(key));
    }

    pub(crate) fn forget_waves(&self) {
        *lock(&self.0.waves) = Waves::default();
    }

    pub fn cluster_feedback(&self, cluster: ClusterId, urn: Option<&str>, kind: ClusterFeedback) {
        if let Some(urn) = urn {
            lock(&self.0.waves)
                .clusters
                .insert(urn.to_string(), cluster);
        }
        let body = json!({ "clusterId": cluster.wire(), "type": kind });
        self.0
            .player
            .send_taste(Call::post("/recommendations/feedback").json(&body).quiet());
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
                for session in waves.sessions.values_mut() {
                    if !session.owned.contains(&note.urn)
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

    pub(crate) fn wave_tick(&self) {
        let queue = self.0.player.queue();
        let now = self.0.player.now();
        let snapshot = Snapshot {
            track: now.track.clone(),
            index: queue.index,
            len: queue.tracks.len(),
            playing: now.playing,
        };
        let index = queue.index.unwrap_or(0);
        let mut tails = Vec::new();
        let mut steer = Vec::new();
        {
            let mut waves = lock(&self.0.waves);
            for (key, session) in waves.sessions.iter_mut() {
                let last = session.last.replace(snapshot.clone());
                if last.as_ref() == Some(&snapshot) {
                    continue;
                }
                let owned = &session.owned;
                if !queue.tracks.iter().all(|urn| owned.contains(urn)) {
                    session.latched = false;
                }
                let before = last.and_then(|last| last.track);
                let on_wave = now.track.as_ref().is_some_and(|urn| owned.contains(urn));
                let left_wave = before.as_ref().is_some_and(|urn| owned.contains(urn));
                let ahead = queue
                    .tracks
                    .iter()
                    .skip(index + 1)
                    .filter(|urn| owned.contains(*urn))
                    .count();
                let remaining = queue.tracks.len().saturating_sub(index + 1);
                let refill = session.latched
                    && on_wave
                    && ahead <= MIN_TAIL
                    && (now.playing || remaining == 0);
                let ping = before != now.track && (on_wave || left_wave);
                if !refill {
                    let tail: Vec<String> = queue
                        .tracks
                        .iter()
                        .skip(index)
                        .filter(|urn| owned.contains(*urn))
                        .cloned()
                        .collect();
                    if tail.len() >= VISIBLE && session.latched {
                        tails.push((key.clone(), tail));
                    }
                }
                if session.fetching || (!refill && !ping) {
                    continue;
                }
                session.fetching = true;
                steer.push((key.clone(), refill));
            }
        }
        for (key, tail) in tails {
            self.show_tail(&key, tail);
        }
        for (key, refill) in steer {
            let library = self.clone();
            self.0
                .runtime
                .spawn(async move { library.steer(key, refill).await });
        }
    }
}
