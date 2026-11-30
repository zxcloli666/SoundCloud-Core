use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sc_api::Api;
use sc_app::{Event, Family, Slice, Store as AppStore};
use sc_model::Track;
use sc_store::{Doc, Error as StoreError};
use tokio::runtime::Handle;
use tokio::sync::{broadcast, watch};

use crate::autopilot::Pilot;
use crate::clock::now_ms;
use crate::event::{PlayerEvent, QueueEnded, TrackSkipped, TrackStart};
use crate::inputs::Inputs;
use crate::state::{Marks, State};
use crate::stored::Stored;
use crate::view::{PlayerClock, PlayerNow, PlayerQueue};

pub(crate) const EVENTS: usize = 256;

#[derive(Clone, Debug)]
pub struct Timing {
    pub source_retries: Vec<Duration>,
    pub top_up_delay: Duration,
    pub resync: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            source_retries: vec![
                Duration::from_secs(1),
                Duration::from_secs(3),
                Duration::from_secs(8),
            ],
            top_up_delay: Duration::from_millis(180),
            resync: Duration::from_secs(1),
        }
    }
}

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub inputs: Mutex<Inputs>,
    pub pilot: Mutex<Pilot>,
    pub published: Mutex<HashMap<String, Arc<Track>>>,
    pub now: Slice<PlayerNow>,
    pub queue: Slice<PlayerQueue>,
    pub clock: Slice<PlayerClock>,
    pub tracks: Family<Track>,
    pub ended: Event<QueueEnded>,
    pub skipped: Event<TrackSkipped>,
    pub events: broadcast::Sender<PlayerEvent>,
    pub playing: watch::Sender<Option<String>>,
    pub doc: Doc<Stored>,
    pub api: Api,
    pub app_store: AppStore,
    pub runtime: Handle,
    pub timing: Timing,
}

#[derive(Clone)]
pub struct Player(pub(crate) Arc<Inner>);

impl Player {
    pub fn subscribe(&self) -> broadcast::Receiver<PlayerEvent> {
        self.0.events.subscribe()
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.doc.flush().await
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    pub(crate) fn inputs(&self) -> MutexGuard<'_, Inputs> {
        lock(&self.0.inputs)
    }

    pub(crate) fn pilot(&self) -> MutexGuard<'_, Pilot> {
        lock(&self.0.pilot)
    }

    pub(crate) fn read<R>(&self, read: impl FnOnce(&State) -> R) -> R {
        read(&self.state())
    }

    pub(crate) fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.state();
        let before = state.marks();
        let out = change(&mut state);
        self.publish(&mut state, &before);
        out
    }

    pub(crate) fn emit(&self, event: PlayerEvent) {
        let _ = self.0.events.send(event);
    }

    pub(crate) fn publish(&self, state: &mut State, before: &Marks) {
        let now = now_ms();
        if before.playing != state.playing || before.rate != state.rate {
            let pos = state.clock.position(before.playing, before.rate, now);
            state.clock.place(pos, now);
        }
        let same_current = match (&before.current, &state.current) {
            (Some(was), Some(is)) => Arc::ptr_eq(was, is),
            (was, is) => was.is_none() && is.is_none(),
        };
        if before.rev != state.queue.rev || !same_current {
            self.0.queue.set(PlayerQueue::of(state));
            self.sync_tracks(state);
            self.schedule_top_up();
        }
        let view = PlayerNow::of(state);
        if self.0.now.read(|known| *known != view) {
            self.0.now.set(view);
        }
        self.send_clock(state, now);
        self.save(state);
        self.announce(state, before);
    }

    pub(crate) fn send_clock(&self, state: &mut State, now: u64) {
        if !state.clock.dirty {
            return;
        }
        state.clock.dirty = false;
        state.clock.sent = now;
        self.0.clock.set(PlayerClock::of(state));
    }

    fn save(&self, state: &State) {
        let stored = Stored::of(state);
        if self.0.doc.read(|known| *known != stored) {
            self.0.doc.set(stored);
        }
    }

    fn announce(&self, state: &State, before: &Marks) {
        match &state.current {
            Some(track) if before.play_seq != state.play_seq => {
                self.emit(PlayerEvent::Track(TrackStart {
                    track: track.clone(),
                    play_seq: state.play_seq,
                    start: state.start,
                    playing: state.playing,
                }));
            }
            _ if before.playing != state.playing => {
                self.emit(PlayerEvent::Playing(state.playing));
            }
            _ => {}
        }
        if before.volume != state.volume {
            self.emit(PlayerEvent::Volume(state.volume));
        }
        let pitch = state.pitch_effective();
        if before.rate != state.rate || before.pitch != pitch {
            self.emit(PlayerEvent::Speed {
                rate: state.rate,
                pitch,
            });
        }
        if before.ab_loop != state.ab_loop {
            self.emit(PlayerEvent::AbLoop(state.ab_loop));
        }
    }

    fn sync_tracks(&self, state: &State) {
        let mut published = lock(&self.0.published);
        let mut live: HashMap<&str, &Arc<Track>> = HashMap::new();
        for track in state.queue.tracks.iter().chain(state.current.iter()) {
            live.entry(track.urn.as_str()).or_insert(track);
        }
        for (urn, track) in &live {
            match published.get(*urn) {
                Some(known) if Arc::ptr_eq(known, track) => continue,
                Some(known) if known == *track => {}
                _ => {
                    self.0.tracks.set(urn, Track::clone(track));
                }
            }
            published.insert(urn.to_string(), Arc::clone(track));
        }
        published.retain(|urn, _| {
            let keep = live.contains_key(urn.as_str());
            if !keep {
                self.0.tracks.remove(urn);
            }
            keep
        });
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
