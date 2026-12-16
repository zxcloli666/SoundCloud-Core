use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use sc_api::Api;
use sc_app::{Event, Slice, Store as AppStore};
use sc_store::{Doc, Error as StoreError};
use tokio::runtime::Handle;
use tokio::sync::{broadcast, watch};
use tokio::task::AbortHandle;

use crate::autopilot::Pilot;
use crate::clock::now_ms;
use crate::event::{PlayerEvent, QueueEnded, TrackSkipped, TrackStart};
use crate::inputs::Inputs;
use crate::state::{Marks, State};
use crate::stored::Stored;
use crate::taste::TasteNote;
use crate::telemetry::TelemetryQueue;
use crate::view::{PlayerClock, PlayerNow, PlayerQueue, PlayerSleep};

pub(crate) const EVENTS: usize = 256;

#[derive(Clone, Debug)]
pub struct Timing {
    pub source_retries: Vec<Duration>,
    pub top_up_delay: Duration,
    pub resync: Duration,
    pub taste_wait: Duration,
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
            taste_wait: Duration::from_secs(2),
        }
    }
}

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub inputs: Mutex<Inputs>,
    pub pilot: Mutex<Pilot>,
    pub now: Slice<PlayerNow>,
    pub queue: Slice<PlayerQueue>,
    pub clock: Slice<PlayerClock>,
    pub sleep: Slice<PlayerSleep>,
    pub ended: Event<QueueEnded>,
    pub skipped: Event<TrackSkipped>,
    pub events: broadcast::Sender<PlayerEvent>,
    pub notes: broadcast::Sender<TasteNote>,
    pub taste: watch::Sender<usize>,
    pub playing: watch::Sender<Option<String>>,
    pub clock_tx: watch::Sender<PlayerClock>,
    pub drawing: watch::Receiver<bool>,
    pub clock_task: Mutex<Option<AbortHandle>>,
    pub telemetry_task: Mutex<Option<AbortHandle>>,
    pub doc: Doc<Stored>,
    pub telemetry: TelemetryQueue,
    pub api: Api,
    pub app_store: AppStore,
    pub store: sc_store::Store,
    pub runtime: Handle,
    pub timing: Timing,
    pub short_track_min_ms: AtomicU64,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut task) = self.clock_task.lock()
            && let Some(handle) = task.take()
        {
            handle.abort();
        }
        if let Ok(mut task) = self.telemetry_task.lock()
            && let Some(handle) = task.take()
        {
            handle.abort();
        }
    }
}

#[derive(Clone)]
pub struct Player(pub(crate) Arc<Inner>);

#[derive(Clone)]
pub(crate) struct PlayerWeak(Weak<Inner>);

impl PlayerWeak {
    pub(crate) fn upgrade(&self) -> Option<Player> {
        self.0.upgrade().map(Player)
    }
}

impl Player {
    pub(crate) fn downgrade(&self) -> PlayerWeak {
        PlayerWeak(Arc::downgrade(&self.0))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<PlayerEvent> {
        self.0.events.subscribe()
    }

    pub(crate) fn subscribe_deck(&self) -> (broadcast::Receiver<PlayerEvent>, u64) {
        let state = self.state();
        (self.0.events.subscribe(), state.seek_seq)
    }

    pub fn clock(&self) -> PlayerClock {
        self.read(PlayerClock::of)
    }

    pub fn watch_clock(&self) -> watch::Receiver<PlayerClock> {
        self.0.clock_tx.subscribe()
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.doc.flush().await?;
        self.0.telemetry.flush().await
    }

    pub fn set_telemetry_timing(&self, short_track_min_ms: u64, retry_base: Duration) {
        self.0
            .short_track_min_ms
            .store(short_track_min_ms, Ordering::Relaxed);
        self.0.telemetry.set_retry_base(retry_base);
    }

    pub(crate) fn short_track_min_ms(&self) -> u64 {
        self.0.short_track_min_ms.load(Ordering::Relaxed)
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
        let rate_changed = (before.effective_rate - state.effective_rate()).abs() > 1e-6;
        if before.playing != state.playing || rate_changed {
            let pos = state.clock.position(before.playing, before.clock_rate, now);
            let at = if state.playing {
                now.max(state.clock.at)
            } else {
                now
            };
            state.clock.place(pos, at);
        }
        let same_current = match (&before.current, &state.current) {
            (Some(was), Some(is)) => Arc::ptr_eq(was, is),
            (was, is) => was.is_none() && is.is_none(),
        };
        if before.rev != state.queue.rev || !same_current {
            self.0.queue.set(PlayerQueue::of(state));
            self.schedule_top_up();
        }
        let view = PlayerNow::of(state);
        if self.0.now.read(|known| *known != view) {
            self.0.now.set(view);
        }
        if state.clock.dirty {
            self.notify_clock(state);
        }
        self.send_clock(state, now);
        self.save(state);
        self.announce(state, before);
    }

    pub(crate) fn notify_clock(&self, state: &State) {
        self.0.clock_tx.send_replace(PlayerClock::of(state));
    }

    pub(crate) fn send_clock(&self, state: &mut State, now: u64) {
        if !state.clock.dirty || !*self.0.drawing.borrow() {
            return;
        }
        state.clock.dirty = false;
        state.clock.sent = now;
        self.0.clock.set_if_changed(PlayerClock::of(state));
    }

    fn save(&self, state: &State) {
        let stored = Stored::of(state);
        if self.0.doc.read(|known| *known != stored) {
            self.0.doc.set(stored);
        }
    }

    fn announce(&self, state: &mut State, before: &Marks) {
        let restored = std::mem::take(&mut state.restored);
        match &state.current {
            Some(track) if before.play_seq != state.play_seq => {
                self.emit(PlayerEvent::Track(TrackStart {
                    track: track.clone(),
                    play_seq: state.play_seq,
                    start: state.start,
                    playing: state.playing,
                    fresh: !restored,
                }));
            }
            None if before.current.is_some() => {
                self.emit(PlayerEvent::Clear);
            }
            _ if before.playing != state.playing => {
                self.emit(PlayerEvent::Playing(state.playing));
            }
            _ => {}
        }
        if before.volume != state.volume {
            self.emit(PlayerEvent::Volume(state.volume));
        }
        if before.fade != state.fade {
            self.emit(PlayerEvent::Fade(state.fade));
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
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
