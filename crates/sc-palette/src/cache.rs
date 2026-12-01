use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;

pub const CACHE_LIMIT: usize = 48;

pub(crate) type Waiter<T> = watch::Receiver<Option<Option<T>>>;

pub(crate) struct SlotCache<T> {
    state: Arc<Mutex<CacheState<T>>>,
}

struct CacheState<T> {
    lru: Lru<T>,
    inflight: HashMap<String, Waiter<T>>,
}

struct Lru<T> {
    cap: usize,
    entries: VecDeque<(String, T)>,
}

pub(crate) enum Flight<T> {
    Hit(T),
    Join(Waiter<T>),
    Leader(FlightGuard<T>, Waiter<T>),
}

pub(crate) struct FlightGuard<T> {
    cache: SlotCache<T>,
    key: String,
    tx: Option<watch::Sender<Option<Option<T>>>>,
}

impl<T> Clone for SlotCache<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}

impl<T: Clone> SlotCache<T> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState {
                lru: Lru {
                    cap,
                    entries: VecDeque::with_capacity(cap),
                },
                inflight: HashMap::new(),
            })),
        }
    }

    pub(crate) fn begin(&self, key: &str) -> Flight<T> {
        let mut state = lock(&self.state);
        if let Some(value) = state.lru.get(key) {
            return Flight::Hit(value);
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

impl<T> FlightGuard<T> {
    pub(crate) fn finish(mut self, value: Option<T>)
    where
        T: Clone,
    {
        let tx = self.tx.take();
        {
            let mut state = lock(&self.cache.state);
            state.inflight.remove(&self.key);
            if let Some(item) = value.clone() {
                state.lru.insert(self.key.clone(), item);
            }
        }
        if let Some(tx) = tx {
            tx.send_replace(Some(value));
        }
    }
}

impl<T> Drop for FlightGuard<T> {
    fn drop(&mut self) {
        let Some(tx) = self.tx.take() else {
            return;
        };
        lock(&self.cache.state).inflight.remove(&self.key);
        tx.send_replace(Some(None));
    }
}

impl<T: Clone> Lru<T> {
    fn get(&mut self, key: &str) -> Option<T> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(pos)?;
        let value = entry.1.clone();
        self.entries.push_back(entry);
        Some(value)
    }

    fn insert(&mut self, key: String, value: T) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        }
        if self.cap == 0 {
            return;
        }
        if self.entries.len() >= self.cap {
            self.entries.pop_front();
        }
        self.entries.push_back((key, value));
    }
}

pub(crate) async fn wait<T: Clone>(mut rx: Waiter<T>) -> Option<T> {
    rx.wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|value| value.clone().flatten())
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
