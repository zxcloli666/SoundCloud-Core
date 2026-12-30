mod step;

use std::sync::Arc;

use sc_model::{Track, canonical_track_urn};

use crate::clock::now_ms;
use crate::event::PlayerEvent;
use crate::player::Player;
use crate::queue::Queue;
use crate::sound::restarts_on_prev;
use crate::types::{Action, QueueContext, QueueContextKind};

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
        let apply_context = context.is_some() && self.allowed(Action::Control);
        self.reset_pilot();
        self.change(|state| {
            let current = start(&mut state.queue);
            state.begin(current, 0.0);
            if !apply_context {
                return;
            }
            let (applied, similar_seed) = match &context {
                Some(ctx) if ctx.kind == QueueContextKind::Similar && ctx.id.is_none() => {
                    let seed = state.current_urn().and_then(canonical_track_urn);
                    if seed.is_some() {
                        (context.clone(), seed)
                    } else {
                        (None, None)
                    }
                }
                other => (other.clone(), None),
            };
            if let Some(ctx) = applied {
                state.queue.context = Some(ctx.clone());
                self.arm_loaded(
                    &ctx,
                    similar_seed,
                    state.queue.shuffle,
                    state.queue.tracks.len(),
                );
            }
        });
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
}
