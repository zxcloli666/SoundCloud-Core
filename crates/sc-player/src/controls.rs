use std::sync::Arc;

use sc_model::Track;

use crate::autopilot::Advance;
use crate::clock::now_ms;
use crate::event::{EndReason, PlayerEvent, QueueEnded, TrackSkipped};
use crate::player::Player;
use crate::queue::{Queue, Tracks};
use crate::sound::restarts_on_prev;
use crate::state::State;
use crate::types::{Action, QueueContext, RepeatMode};

enum Then {
    Nothing,
    Pilot(Arc<Track>),
    Ended(EndReason),
}

impl Player {
    pub fn play(&self, track: Track, queue: Option<Vec<Track>>, context: Option<QueueContext>) {
        self.begin_queue(context, |state| {
            let track = Arc::new(track);
            match queue {
                Some(list) => state.start(track, list.into_iter().map(Arc::new).collect()),
                None => state.append_and_jump(track),
            }
        });
    }

    pub fn play_shelf(&self, track: Track, tracks: Vec<Track>, context: Option<QueueContext>) {
        self.begin_queue(context, |queue| {
            queue.start_shelf(Arc::new(track), tracks.into_iter().map(Arc::new).collect())
        });
    }

    fn begin_queue(
        &self,
        context: Option<QueueContext>,
        start: impl FnOnce(&mut Queue) -> Arc<Track>,
    ) {
        if !self.allowed(Action::Play) {
            return;
        }
        self.reset_pilot();
        self.change(|state| {
            let current = start(&mut state.queue);
            state.begin(current, 0.0);
        });
        if context.is_some() {
            self.set_context(context);
        }
    }

    pub fn play_at(&self, track: Track, at: f64) {
        let at = if at.is_finite() { at.max(0.0) } else { 0.0 };
        if self.read(|state| state.current_urn() == Some(track.urn.as_str())) {
            self.seek(at);
            self.resume();
            return;
        }
        if !self.allowed(Action::Play) {
            return;
        }
        self.reset_pilot();
        let track = Arc::new(track);
        self.change(|state| {
            let current = state.queue.start(track.clone(), vec![track]);
            state.begin(current, at);
        });
    }

    pub fn play_index(&self, index: usize) {
        if !self.allowed(Action::Play) {
            return;
        }
        self.change(|state| {
            let Some(track) = state.queue.tracks.get(index).cloned() else {
                return;
            };
            state.queue.jump(index);
            state.begin(track, 0.0);
        });
    }

    pub fn pause(&self) {
        self.set_playing(Some(false));
    }

    pub fn resume(&self) {
        self.set_playing(Some(true));
    }

    pub fn toggle(&self) {
        self.set_playing(None);
    }

    fn set_playing(&self, playing: Option<bool>) {
        if self.allowed(Action::Control) {
            self.change(|state| {
                self.cancel_advance();
                state.playing = state.current.is_some() && playing.unwrap_or(!state.playing);
            });
        }
    }

    pub fn next(&self) {
        if self.allowed(Action::Skip) {
            self.step(false);
        }
    }

    pub fn advance(&self) {
        if self.allowed(Action::Advance) {
            self.step(true);
        }
    }

    pub fn prev(&self) {
        if !self.allowed(Action::Skip) {
            return;
        }
        if self.read(|state| restarts_on_prev(state.position(), state.audible_from)) {
            self.seek(0.0);
            return;
        }
        let moved = self.change(|state| {
            let (found, skipped) = {
                let inputs = self.inputs();
                state.queue.backward(&|track| inputs.skips(track))
            };
            self.announce_skipped(&skipped);
            let Some(at) = found else {
                return false;
            };
            let track = state.queue.tracks[at].clone();
            state.queue.jump(at);
            state.begin(track, 0.0);
            true
        });
        if !moved {
            self.seek(0.0);
        }
    }

    pub fn seek(&self, pos: f64) {
        if !pos.is_finite() || !self.allowed(Action::Seek) {
            return;
        }
        let pos = pos.max(0.0);
        let mut state = self.state();
        if state.current.is_none() {
            return;
        }
        let before = state.marks();
        self.cancel_advance();
        state.seek_seq += 1;
        state.clock.place(pos, now_ms());
        self.publish(&mut state, &before);
        self.emit(PlayerEvent::Seek(pos));
    }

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

    fn announce_skipped(&self, skipped: &Tracks) {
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
