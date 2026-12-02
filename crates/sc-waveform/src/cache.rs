use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::types::RawWaveform;

pub const CACHE_LIMIT: usize = 256;
pub const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

pub(crate) type Waiter = watch::Receiver<Option<Option<Arc<RawWaveform>>>>;

#[derive(Clone)]
pub(crate) enum Entry {
    Ready(Arc<RawWaveform>),
    Empty,
}

pub(crate) enum Outcome {
    Store(Entry),
    Transient,
}

pub(crate) enum Flight {
    Hit(Entry),
    Join(Waiter),
    Leader(FlightGuard, Waiter),
}

#[derive(Clone)]
pub(crate) struct WaveformCache {
    state: Arc<Mutex<CacheState>>,
}

struct CacheState {
    cap: usize,
    ttl: Duration,
    entries: VecDeque<(String, Entry, Instant)>,
    inflight: HashMap<String, Waiter>,
}

pub(crate) struct FlightGuard {
    cache: WaveformCache,
    key: String,
    tx: Option<watch::Sender<Option<Option<Arc<RawWaveform>>>>>,
}

impl WaveformCache {
    pub(crate) fn new(cap: usize, ttl: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState {
                cap,
                ttl,
                entries: VecDeque::with_capacity(cap.min(CACHE_LIMIT)),
                inflight: HashMap::new(),
            })),
        }
    }

    pub(crate) fn begin(&self, key: &str, now: Instant) -> Flight {
        let mut state = lock(&self.state);
        if let Some(pos) = state.entries.iter().position(|(k, _, _)| k == key) {
            if now < state.entries[pos].2 {
                let entry = state.entries.remove(pos).unwrap();
                let value = entry.1.clone();
                state.entries.push_back(entry);
                return Flight::Hit(value);
            }
            state.entries.remove(pos);
        }
        if let Some(rx) = state.inflight.get(key) {
            return Flight::Join(rx.clone());
        }
        let (tx, rx) = watch::channel(None);
        state.inflight.insert(key.to_owned(), rx.clone());
        let guard = FlightGuard {
            cache: self.clone(),
            key: key.to_owned(),
            tx: Some(tx),
        };
        Flight::Leader(guard, rx)
    }
}

impl FlightGuard {
    pub(crate) fn finish(mut self, outcome: Outcome, now: Instant) {
        let tx = self.tx.take();
        let delivered = {
            let mut state = lock(&self.cache.state);
            state.inflight.remove(&self.key);
            match outcome {
                Outcome::Store(entry) => {
                    let raw = match &entry {
                        Entry::Ready(raw) => Some(raw.clone()),
                        Entry::Empty => None,
                    };
                    if let Some(expires_at) = now.checked_add(state.ttl) {
                        insert(&mut state, self.key.clone(), entry, expires_at);
                    }
                    raw
                }
                Outcome::Transient => None,
            }
        };
        if let Some(tx) = tx {
            tx.send_replace(Some(delivered));
        }
    }
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        let Some(tx) = self.tx.take() else {
            return;
        };
        lock(&self.cache.state).inflight.remove(&self.key);
        tx.send_replace(Some(None));
    }
}

fn insert(state: &mut CacheState, key: String, entry: Entry, expires_at: Instant) {
    if let Some(pos) = state.entries.iter().position(|(k, _, _)| k == &key) {
        state.entries.remove(pos);
    }
    if state.cap == 0 {
        return;
    }
    if state.entries.len() >= state.cap {
        state.entries.pop_front();
    }
    state.entries.push_back((key, entry, expires_at));
}

pub(crate) async fn wait(mut rx: Waiter) -> Option<Arc<RawWaveform>> {
    rx.wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|value| value.clone().flatten())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
