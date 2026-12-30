use std::sync::Arc;

use sc_model::Track;

use crate::autopilot::Advance;
use crate::event::{EndReason, PlayerEvent, QueueEnded, TrackSkipped};
use crate::player::Player;
use crate::queue::Tracks;
use crate::state::State;
use crate::types::RepeatMode;

enum Then {
    Nothing,
    Pilot(Arc<Track>),
    Ended(EndReason),
}

impl Player {
    pub(crate) fn step(&self, natural: bool) {
        let ended = self.change(|state| {
            if natural
                && state.queue.repeat == RepeatMode::One
                && let Some(track) = state.current.clone()
            {
                state.begin(track, 0.0);
                return None;
            }
            match self.forward(state) {
                Then::Nothing => None,
                Then::Pilot(seed) => {
                    self.autopilot(seed);
                    None
                }
                Then::Ended(reason) => Some(reason),
            }
        });
        if let Some(reason) = ended {
            self.ended(reason);
        }
    }

    fn forward(&self, state: &mut State) -> Then {
        let wrap = state.queue.repeat == RepeatMode::All;
        let (found, skipped) = {
            let inputs = self.inputs();
            state.queue.forward(wrap, &|track| inputs.skips(track))
        };
        self.announce_skipped(&skipped);
        if let Some(at) = found {
            let track = state.queue.tracks[at].clone();
            state.queue.jump(at);
            state.begin(track, 0.0);
            return Then::Nothing;
        }
        let seed = state
            .current
            .clone()
            .or_else(|| state.queue.tracks.last().cloned());
        match seed {
            None => Then::Nothing,
            Some(_) if wrap => {
                state.playing = false;
                Then::Ended(EndReason::Stopped)
            }
            Some(seed) => Then::Pilot(seed),
        }
    }

    pub(crate) fn has_next(&self, state: &State) -> bool {
        let inputs = self.inputs();
        state
            .queue
            .tracks
            .iter()
            .skip(state.queue.next_slot().unwrap_or(0))
            .any(|track| !inputs.skips(track))
    }

    pub(crate) fn step_on(&self, seed: &Track, advance: Advance) -> bool {
        match self.change(|state| {
            if !self.pending(state, seed, advance) || self.inputs().director.is_some() {
                return Then::Nothing;
            }
            self.forward(state)
        }) {
            Then::Nothing => true,
            Then::Pilot(_) => false,
            Then::Ended(reason) => {
                self.ended(reason);
                true
            }
        }
    }

    pub(crate) fn stop(&self, seed: &Track, advance: Advance, reason: EndReason) {
        let stopped = self.change(|state| {
            if !self.pending(state, seed, advance) || self.inputs().director.is_some() {
                return false;
            }
            if self.has_next(state) && matches!(self.forward(state), Then::Nothing) {
                return false;
            }
            state.playing = false;
            true
        });
        if stopped {
            self.ended(reason);
        }
    }

    fn ended(&self, reason: EndReason) {
        tracing::debug!(?reason, "[Player] queue ended");
        self.emit(PlayerEvent::Ended(reason));
        self.0.ended.emit(&QueueEnded { reason });
    }

    pub(super) fn announce_skipped(&self, skipped: &Tracks) {
        if skipped.is_empty() {
            return;
        }
        let inputs = self.inputs();
        for track in skipped {
            if let Some(reason) = inputs.skip_reason(track) {
                self.0.skipped.emit(&TrackSkipped {
                    urn: track.urn.clone(),
                    title: track.title.clone(),
                    reason,
                });
            }
        }
    }
}
