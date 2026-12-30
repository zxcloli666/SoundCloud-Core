mod arm;
mod continuation;
pub(crate) mod fetch;
mod source;
mod top_up;

use std::collections::HashSet;
use std::sync::Arc;

use sc_model::Track;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::AbortHandle;

use crate::player::Player;
use crate::state::State;
use crate::types::{QueueContextKind, QueueOrigin};
use continuation::{continuation, continue_from};

pub(crate) use fetch::segment;
pub(crate) use source::Source;

const LOCAL_PREFIX: &str = "local:tracks:";

pub(crate) type Shared = Arc<AsyncMutex<Source>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Advance {
    session: u64,
    id: u64,
}

#[derive(Default)]
pub(crate) struct Pilot {
    pub session: u64,
    pub source: Option<Shared>,
    in_flight: Option<Advance>,
    next_id: u64,
    pub topping: Option<String>,
    pub timer: Option<AbortHandle>,
    pub preload: Option<AbortHandle>,
}

impl Player {
    fn library_wave(&self) -> bool {
        self.read(|s| {
            s.queue.context.as_ref().is_some_and(|c| {
                matches!(
                    c.kind,
                    QueueContextKind::Wave | QueueContextKind::ArtistWave
                ) || (c.kind == QueueContextKind::Similar && c.id.is_some())
            })
        })
    }

    pub(crate) fn advancing(&self) -> bool {
        self.pilot().in_flight.is_some()
    }

    pub(crate) fn reset_pilot(&self) {
        let mut pilot = self.pilot();
        if let Some(preload) = pilot.preload.take() {
            preload.abort();
        }
        pilot.session += 1;
        pilot.source = None;
        pilot.topping = None;
    }

    pub(crate) fn cancel_advance(&self) {
        if self.pilot().in_flight.take().is_some() {
            self.0.queue_changed.send_modify(|_| {});
        }
    }

    pub(crate) fn autopilot(&self, seed: Arc<Track>) {
        if self.inputs().director.is_some() {
            return;
        }
        let advance = {
            let mut pilot = self.pilot();
            if pilot
                .in_flight
                .is_some_and(|active| active.session == pilot.session)
            {
                tracing::debug!("[Player] autopilot already in flight");
                return;
            }
            pilot.next_id += 1;
            let advance = Advance {
                session: pilot.session,
                id: pilot.next_id,
            };
            pilot.in_flight = Some(advance);
            advance
        };
        let weak = self.downgrade();
        self.0.runtime.spawn(async move {
            let ended = continue_from(&weak, &seed, advance).await;
            let Some(player) = weak.upgrade() else {
                return;
            };
            if let Some(reason) = ended {
                player.stop(&seed, advance, reason);
            }
            let mut pilot = player.pilot();
            if pilot.in_flight == Some(advance) {
                pilot.in_flight = None;
            }
        });
    }

    pub(crate) fn pending(&self, state: &State, seed: &Track, advance: Advance) -> bool {
        let pilot = self.pilot();
        pilot.in_flight == Some(advance)
            && pilot.session == advance.session
            && state.current_urn() == Some(seed.urn.as_str())
    }

    pub(super) fn stale(&self, seed: &Track, advance: Advance) -> bool {
        self.read(|state| !self.pending(state, seed, advance))
    }

    pub(crate) fn set_source(&self, source: Option<Source>) -> Option<Shared> {
        let shared = source.map(|source| Arc::new(AsyncMutex::new(source)));
        let mut pilot = self.pilot();
        if let Some(preload) = pilot.preload.take() {
            preload.abort();
        }
        pilot.session += 1;
        pilot.topping = None;
        pilot.source = shared.clone();
        shared
    }

    pub(crate) fn drop_source(&self, source: &Shared) {
        let mut pilot = self.pilot();
        if holds(&pilot, source) {
            pilot.source = None;
        }
    }

    pub(crate) fn is_source(&self, source: &Shared) -> bool {
        holds(&self.pilot(), source)
    }

    pub(crate) fn queued(&self, urn: &str) -> bool {
        self.read(|state| state.queue.contains(urn))
    }

    pub(crate) fn unqueued(&self, tracks: Vec<Track>) -> Vec<Track> {
        let known: HashSet<String> = self.read(|state| {
            state
                .queue
                .tracks
                .iter()
                .map(|track| track.urn.clone())
                .collect()
        });
        let mut seen = HashSet::new();
        tracks
            .into_iter()
            .filter(|track| !known.contains(&track.urn) && seen.insert(track.urn.clone()))
            .collect()
    }

    fn append_candidates(
        &self,
        tracks: Vec<Track>,
        source: Option<&Shared>,
        session: u64,
        seed: &str,
    ) -> bool {
        if self.inputs().director.is_some() {
            return false;
        }
        self.change(|state| {
            let pilot = self.pilot();
            if pilot.session != session
                || match source {
                    Some(active) => !holds(&pilot, active),
                    None => state.current_urn() != Some(seed),
                }
            {
                return false;
            }
            let mut ids: HashSet<_> = state.queue.tracks.iter().map(|t| t.urn.clone()).collect();
            let fresh: Vec<_> = tracks
                .into_iter()
                .filter(|t| ids.insert(t.urn.clone()))
                .map(Arc::new)
                .collect();
            let added = !fresh.is_empty();
            state
                .queue
                .add(fresh, source.is_none().then_some(QueueOrigin::Auto));
            added
        })
    }

    pub(crate) fn shown_wave(&self, tracks: Vec<Track>, hide_liked: bool) -> Vec<Track> {
        let inputs = self.inputs();
        tracks
            .into_iter()
            .filter(|track| inputs.shown_wave(track, hide_liked))
            .collect()
    }
}

fn holds(pilot: &Pilot, source: &Shared) -> bool {
    pilot
        .source
        .as_ref()
        .is_some_and(|known| Arc::ptr_eq(known, source))
}

pub(crate) fn is_local(urn: &str) -> bool {
    urn.starts_with(LOCAL_PREFIX)
}
