use std::sync::Arc;

use sc_model::Track;
use serde_json::Value;

use crate::player::Player;
use crate::queue::Tracks;
use crate::state::State;
use crate::types::{Action, QueueOrigin, RepeatMode};

impl Player {
    pub fn set_queue(&self, tracks: Vec<Track>) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| {
            let current = state.current_urn().map(str::to_owned);
            state.queue.set(wrap(tracks), current.as_deref());
        });
    }

    pub fn add(&self, tracks: Vec<Track>, origin: Option<QueueOrigin>) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| state.queue.add(wrap(tracks), origin));
    }

    pub fn wave_snapshot(&self) -> (u64, crate::PlayerQueue, crate::PlayerNow, bool) {
        self.read(|s| {
            (
                s.queue.rev,
                crate::PlayerQueue::of(s),
                crate::PlayerNow::of(s),
                self.has_next(s),
            )
        })
    }

    pub fn begin_wave_refill(&self, revision: u64) {
        self.read(|s| {
            if s.queue.rev == revision {
                self.0.queue_changed.send_replace(None);
            }
        });
    }

    pub fn queue_revision(&self) -> u64 {
        self.read(|state| state.queue.rev)
    }

    pub fn append_wave_if_current(&self, revision: u64, tracks: Vec<Track>) -> bool {
        if !self.allowed(Action::Control) {
            return false;
        }
        self.change(|state| {
            if state.queue.rev != revision {
                return false;
            }
            if tracks.is_empty() {
                self.0.queue_changed.send_replace(Some(revision));
            }
            state.queue.add(wrap(tracks), None);
            true
        })
    }

    pub fn add_next(&self, tracks: Vec<Track>) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| state.queue.add_next(wrap(tracks)));
    }

    pub fn add_end(&self, tracks: Vec<Track>) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| state.queue.add_end(wrap(tracks)));
    }

    pub fn set_origin(&self, urn: &str, origin: Option<QueueOrigin>) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| state.queue.set_origin(urn, origin));
    }

    pub fn remove(&self, index: usize) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| state.queue.remove(index));
    }

    pub fn move_track(&self, from: usize, to: usize) {
        self.move_with_origin(from, to, None);
    }

    pub(crate) fn move_with_origin(
        &self,
        from: usize,
        to: usize,
        moved: Option<crate::args::PlayerOrigin>,
    ) -> bool {
        if !self.allowed(Action::Control) {
            return moved.is_none();
        }
        self.change(|state| {
            let q = &mut state.queue;
            if moved.as_ref().is_some_and(|target| {
                let first = q
                    .index
                    .map_or(0, |i| i.saturating_add(usize::from(!q.detached)));
                from < first || to < first || q.tracks.get(from).is_none_or(|t| t.urn != target.urn)
            }) {
                return false;
            }
            if !q.move_track(from, to) {
                return moved.is_none();
            }
            if let Some(target) = moved {
                q.set_origin(&target.urn, target.origin);
            }
            true
        })
    }

    pub fn clear(&self) -> usize {
        if !self.allowed(Action::Control) {
            return 0;
        }
        self.change(|state| {
            let current = state.current_urn().map(str::to_owned);
            let count = state.queue.tracks.len();
            if let Some(cleared) = state.queue.clear(current.as_deref()) {
                state.cleared = Some(cleared);
            }
            count
        })
    }

    pub fn undo_clear(&self) -> bool {
        if !self.allowed(Action::Control) {
            return false;
        }
        self.change(|state| {
            let Some(cleared) = state.cleared.take() else {
                return false;
            };
            let current = state.current_urn().map(str::to_owned);
            state.queue.restore(cleared, current.as_deref());
            true
        })
    }

    pub fn toggle_shuffle(&self) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| {
            let current = state.current_urn().map(str::to_owned);
            state.queue.toggle_shuffle(current.as_deref());
        });
        self.rearm();
    }

    pub fn set_shuffle(&self, on: bool) {
        if !self.allowed(Action::Control) {
            return;
        }
        if self.read(|state| state.queue.shuffle) != on {
            self.change(|state| {
                let current = state.current_urn().map(str::to_owned);
                state.queue.toggle_shuffle(current.as_deref());
            });
            self.rearm();
        }
    }

    pub fn toggle_repeat(&self) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| {
            state.queue.repeat = state.queue.repeat.cycled();
            state.queue.touch();
        });
    }

    pub fn set_repeat(&self, repeat: RepeatMode) {
        if !self.allowed(Action::Control) {
            return;
        }
        self.change(|state| {
            state.queue.repeat = repeat;
            state.queue.touch();
        });
    }

    pub fn replace_track(&self, track: Track) {
        self.replace_tracks(vec![track]);
    }

    pub fn replace_tracks(&self, tracks: Vec<Track>) {
        self.change(|state| {
            for track in tracks {
                let known = state
                    .current
                    .iter()
                    .chain(state.queue.tracks.iter())
                    .find(|known| known.urn == track.urn)
                    .cloned();
                let Some(known) = known else {
                    continue;
                };
                let fresh = merged(&known, track);
                if fresh != *known {
                    replace_everywhere(state, Arc::new(fresh));
                }
            }
        });
    }
}

fn wrap(tracks: Vec<Track>) -> Tracks {
    tracks.into_iter().map(Arc::new).collect()
}

fn replace_everywhere(state: &mut State, track: Arc<Track>) {
    let swap = |slot: &mut Arc<Track>| {
        if slot.urn == track.urn {
            *slot = track.clone();
        }
    };
    state.current.iter_mut().for_each(swap);
    state.queue.tracks.iter_mut().for_each(swap);
    if let Some(original) = &mut state.queue.original {
        original.iter_mut().for_each(swap);
    }
    state.queue.touch();
}

fn merged(known: &Track, fresh: Track) -> Track {
    let (Ok(Value::Object(mut base)), Ok(Value::Object(patch))) =
        (serde_json::to_value(known), serde_json::to_value(&fresh))
    else {
        return fresh;
    };
    for (key, value) in patch {
        if !value.is_null() {
            base.insert(key, value);
        }
    }
    serde_json::from_value(Value::Object(base)).unwrap_or(fresh)
}
