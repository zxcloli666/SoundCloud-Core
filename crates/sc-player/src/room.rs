use std::sync::Arc;

use sc_model::Track;

use crate::clock::{Clock, now_ms};
use crate::event::PlayerEvent;
use crate::inputs::StartGate;
use crate::player::Player;
use crate::queue::Queue;
use crate::sound::clamp_rate;
use crate::state::State;
use crate::types::AbLoop;

const NUDGE_MIN: f64 = 0.90;
const NUDGE_MAX: f64 = 1.10;

pub struct SavedQueue {
    queue: Queue,
    current: Option<Arc<Track>>,
    pos: f64,
    rate: f64,
    ab_loop: Option<AbLoop>,
}

impl SavedQueue {
    fn of(state: &State) -> Self {
        Self {
            queue: state.queue.clone(),
            current: state.current.clone(),
            pos: state.position(),
            rate: state.rate,
            ab_loop: state.ab_loop,
        }
    }
}

impl Player {
    pub fn set_start_gate(&self, gate: Option<StartGate>) {
        let installed = gate.is_some();
        self.inputs().start_gate = gate;
        if installed {
            self.emit(PlayerEvent::DropCopy);
        }
    }

    pub fn set_room_crossfade(&self, enabled: bool) {
        self.inputs().room_crossfade = enabled;
    }

    pub fn request_crossfade(&self, ms: Option<u64>) {
        self.inputs().requested_crossfade_ms = ms.filter(|ms| *ms > 0);
    }

    pub fn set_rate_nudge(&self, factor: f64) {
        let factor = if factor.is_finite() {
            factor.clamp(NUDGE_MIN, NUDGE_MAX)
        } else {
            1.0
        };
        let changed = {
            let mut inputs = self.inputs();
            let diff = (inputs.rate_nudge - factor).abs() > 0.0005;
            if diff {
                inputs.rate_nudge = factor;
            }
            diff
        };
        if changed {
            self.change(|state| state.rate_nudge = factor);
            self.emit(PlayerEvent::Nudge(factor));
        }
    }

    pub fn peek_saved_queue(&self) -> SavedQueue {
        self.read(SavedQueue::of)
    }

    pub fn take_saved_queue(&self) -> SavedQueue {
        self.reset_pilot();
        self.change(|state| {
            let saved = SavedQueue::of(state);
            state.ab_loop = None;
            saved
        })
    }

    pub fn restore_saved_queue(&self, saved: SavedQueue) {
        self.restore_queue(saved, false);
    }

    pub fn restore_queue(&self, saved: SavedQueue, playing: bool) {
        self.reset_pilot();
        self.set_rate_nudge(1.0);
        self.change(|state| {
            let mut queue = saved.queue;
            queue.rev = state.queue.rev + 1;
            state.queue = queue;
            state.playing = playing && saved.current.is_some();
            state.current = saved.current;
            state.play_seq += 1;
            state.start = saved.pos;
            state.rate = saved.rate;
            state.ab_loop = saved.ab_loop;
            state.audible_from = 0.0;
            state.restored = true;
            state.clock = Clock::starting(saved.pos);
        });
    }

    pub fn room_follow_track(
        &self,
        track: Track,
        next: Option<Track>,
        playing: bool,
        crossfade_ms: Option<u64>,
    ) {
        self.reset_pilot();
        self.request_crossfade(crossfade_ms);
        let track = Arc::new(track);
        let mut list = vec![track.clone()];
        if let Some(next) = next
            && next.urn != track.urn
        {
            list.push(Arc::new(next));
        }
        self.change(|state| {
            state.queue.tracks = list;
            state.queue.original = None;
            state.queue.index = Some(0);
            state.queue.detached = false;
            state.queue.origins.clear();
            state.queue.context = None;
            state.queue.cursor = None;
            state.queue.touch();
            state.begin(track, 0.0);
            state.playing = playing;
        });
    }

    pub fn room_set_upcoming(&self, next: Option<Track>) {
        self.change(|state| {
            let Some(current) = state.current.clone() else {
                return;
            };
            let current_next = state.queue.tracks.get(1).map(|track| track.urn.as_str());
            let wanted = next.as_ref().filter(|track| track.urn != current.urn);
            if current_next == wanted.map(|track| track.urn.as_str()) {
                return;
            }
            let mut list = vec![current];
            if let Some(next) = wanted {
                list.push(Arc::new(next.clone()));
            }
            state.queue.tracks = list;
            state.queue.original = None;
            state.queue.index = Some(0);
            state.queue.detached = false;
            state.queue.touch();
        });
    }

    pub fn room_set_playing(&self, playing: bool) {
        self.change(|state| state.playing = playing && state.current.is_some());
    }

    pub fn room_set_rate(&self, rate: f64) {
        self.change(|state| state.rate = clamp_rate(rate));
    }

    pub fn room_align(&self, pos: f64) {
        if !pos.is_finite() {
            return;
        }
        let pos = pos.max(0.0);
        let mut state = self.state();
        if state.current.is_none() {
            return;
        }
        let before = state.marks();
        state.seek_seq += 1;
        state.clock.place(pos, now_ms());
        self.publish(&mut state, &before);
        self.emit(PlayerEvent::Align(pos));
    }

    pub fn room_replay(&self) {
        if self.read(|state| state.current.is_some()) {
            self.emit(PlayerEvent::Replay);
        }
    }

    pub(crate) fn start_gate(&self) -> Option<StartGate> {
        self.inputs().start_gate.clone()
    }

    pub(crate) fn has_start_gate(&self) -> bool {
        self.inputs().start_gate.is_some()
    }

    pub(crate) fn room_crossfade(&self) -> bool {
        self.inputs().room_crossfade
    }

    pub(crate) fn take_requested_crossfade(&self) -> Option<u64> {
        self.inputs().requested_crossfade_ms.take()
    }

    pub(crate) fn rate_nudge(&self) -> f64 {
        self.inputs().rate_nudge
    }
}
