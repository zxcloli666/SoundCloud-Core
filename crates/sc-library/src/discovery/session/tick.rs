use std::collections::HashSet;

use sc_player::{QueueContextKind, WaveSnapshot};

use super::{Snapshot, VISIBLE};
use crate::discovery::play::wave_context;
use crate::keys::ListKey;
use crate::library::{Library, lock};

const MIN_TAIL: usize = 4;

impl Library {
    pub(crate) fn wave_tick(&self) {
        let WaveSnapshot {
            revision,
            queue,
            now,
            playable,
            advancing,
        } = self.0.player.wave_snapshot();
        if self.0.auth.logged_in()
            && !queue.tracks.is_empty()
            && let Some(context) = &queue.context
        {
            let key = match context.kind {
                QueueContextKind::Wave => Some(ListKey::HomeWave),
                QueueContextKind::Similar => {
                    context.id.clone().map(|urn| ListKey::SimilarWave { urn })
                }
                QueueContextKind::ArtistWave => {
                    context.id.clone().map(|id| ListKey::ArtistWave { id })
                }
                _ => None,
            };
            if let Some(key) = key {
                let missing = !lock(&self.0.waves).sessions.contains_key(&key);
                if missing {
                    self.start_session(&key, &[], String::new());
                }
                if let Some(session) = lock(&self.0.waves).sessions.get_mut(&key)
                    && !session.latched
                {
                    session.latched = true;
                    session.last = None;
                    session.owned.extend(
                        queue
                            .tracks
                            .iter()
                            .filter(|id| !queue.origins.contains_key(*id))
                            .cloned(),
                    );
                }
            }
        }
        let snapshot = Snapshot {
            revision,
            track: now.track.clone(),
            index: queue.index,
            len: queue.tracks.len(),
            playing: now.playing,
            playable,
            advancing,
        };
        let index = queue.index.unwrap_or(0);
        let next = index.saturating_add(usize::from(!queue.detached));
        let mut tails = Vec::new();
        let mut steer = Vec::new();
        {
            let mut waves = lock(&self.0.waves);
            for (key, session) in waves.sessions.iter_mut() {
                let last = session.last.replace(snapshot.clone());
                if last.as_ref() == Some(&snapshot) {
                    continue;
                }
                if session.latched
                    && (queue.context != wave_context(key) || queue.tracks.is_empty())
                {
                    session.latched = false;
                    session.invalidate();
                    continue;
                }
                if !session.latched {
                    continue;
                }
                let live: HashSet<&String> = queue.tracks.iter().collect();
                session
                    .owned
                    .retain(|id| live.contains(id) && !queue.origins.contains_key(id));
                session.decided.retain(|id, _| live.contains(id));
                let owned = &session.owned;
                let before = last.and_then(|last| last.track);
                let on_wave = now.track.as_ref().is_some_and(|urn| owned.contains(urn));
                let left_wave = before.as_ref().is_some_and(|urn| owned.contains(urn));
                let ahead = queue
                    .tracks
                    .iter()
                    .skip(next)
                    .filter(|urn| owned.contains(*urn))
                    .count();
                let refill = now.track.is_some()
                    && (!playable || (ahead <= MIN_TAIL && (now.playing || advancing)));
                let ping = session.latched && before != now.track && (on_wave || left_wave);
                if !refill {
                    let tail: Vec<String> = queue
                        .tracks
                        .iter()
                        .skip(index)
                        .filter(|urn| owned.contains(*urn))
                        .cloned()
                        .collect();
                    if tail.len() >= VISIBLE && session.latched && session.refresh.is_none() {
                        tails.push((key.clone(), tail));
                    }
                }
                if session.fetching && refill {
                    session.last = None;
                }
                if session.fetching || (!refill && !ping) {
                    continue;
                }
                session.fetching = true;
                steer.push((
                    key.clone(),
                    refill.then_some(revision),
                    session.generation.subscribe(),
                ));
            }
        }
        for (key, tail) in tails {
            self.show_tail(&key, tail);
        }
        for (key, refill, generation) in steer {
            if let Some(revision) = refill {
                self.0.player.begin_wave_refill(revision);
            }
            let library = self.clone();
            self.0
                .runtime
                .spawn(async move { library.steer(key, refill, generation).await });
        }
    }
}
