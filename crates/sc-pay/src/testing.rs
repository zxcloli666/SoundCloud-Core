use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use tokio::sync::{Notify, oneshot};

use crate::clock::Clock;
use crate::window::{PayPageJudge, PayWindow, PayWindowEnd};

struct Waiter {
    until: u64,
    wake: Option<oneshot::Sender<()>>,
}

pub struct HeldClock {
    now: AtomicU64,
    waiters: Mutex<Vec<Waiter>>,
    parked: Notify,
}

impl HeldClock {
    pub fn at(start_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            now: AtomicU64::new(start_ms),
            waiters: Mutex::new(Vec::new()),
            parked: Notify::new(),
        })
    }

    pub fn advance(&self, ms: u64) {
        let now = self.now.fetch_add(ms, Ordering::SeqCst) + ms;
        let ready = {
            let mut waiters = self.waiters.lock().unwrap_or_else(PoisonError::into_inner);
            let mut due = Vec::new();
            let mut left = Vec::new();
            for waiter in waiters.drain(..) {
                if waiter.until <= now {
                    due.push(waiter);
                } else {
                    left.push(waiter);
                }
            }
            *waiters = left;
            due
        };
        for mut waiter in ready {
            if let Some(wake) = waiter.wake.take() {
                let _ = wake.send(());
            }
        }
    }

    pub fn sleeping(&self) -> usize {
        let mut waiters = self.waiters.lock().unwrap_or_else(PoisonError::into_inner);
        waiters.retain(|w| w.wake.as_ref().is_some_and(|tx| !tx.is_closed()));
        waiters.len()
    }

    pub fn has_sleeper_within(&self, max_ms: u64) -> bool {
        let limit = self.now.load(Ordering::SeqCst).saturating_add(max_ms);
        let mut waiters = self.waiters.lock().unwrap_or_else(PoisonError::into_inner);
        waiters.retain(|w| w.wake.as_ref().is_some_and(|tx| !tx.is_closed()));
        waiters.iter().any(|w| w.until <= limit)
    }

    pub async fn wait_sleeper(&self) {
        loop {
            let notified = self.parked.notified();
            if self.sleeping() > 0 {
                return;
            }
            notified.await;
        }
    }

    pub async fn wait_sleep(&self, max_ms: u64) {
        loop {
            let notified = self.parked.notified();
            if self.has_sleeper_within(max_ms) {
                return;
            }
            notified.await;
        }
    }
}

#[async_trait]
impl Clock for HeldClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }

    async fn sleep(&self, ms: u64) {
        let (tx, rx) = oneshot::channel();
        let until = self.now.load(Ordering::SeqCst).saturating_add(ms);
        self.waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Waiter {
                until,
                wake: Some(tx),
            });
        self.parked.notify_waiters();
        let _ = rx.await;
    }
}

#[derive(Clone, Debug)]
pub enum FakeWindowAction {
    Navigate(Vec<String>),
    Close,
    Fail,
    HoldUntilClosed,
    Probe(Vec<String>),
}

pub struct FakePayWindow {
    opened: Mutex<Vec<String>>,
    probed: Mutex<Vec<(String, bool)>>,
    actions: Mutex<VecDeque<FakeWindowAction>>,
    closes: AtomicUsize,
    close_signal: Notify,
    open_signal: Notify,
}

impl FakePayWindow {
    pub fn new(actions: Vec<FakeWindowAction>) -> Arc<Self> {
        Arc::new(Self {
            opened: Mutex::new(Vec::new()),
            probed: Mutex::new(Vec::new()),
            actions: Mutex::new(actions.into()),
            closes: AtomicUsize::new(0),
            close_signal: Notify::new(),
            open_signal: Notify::new(),
        })
    }

    pub fn opened(&self) -> Vec<String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn probed(&self) -> Vec<(String, bool)> {
        self.probed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn close_count(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }

    pub async fn wait_closes(&self, at_least: usize) {
        loop {
            let notified = self.close_signal.notified();
            if self.close_count() >= at_least {
                return;
            }
            notified.await;
        }
    }

    pub async fn wait_open(&self) {
        loop {
            let notified = self.open_signal.notified();
            if !self.opened().is_empty() {
                return;
            }
            notified.await;
        }
    }
}

#[async_trait]
impl PayWindow for FakePayWindow {
    async fn open(&self, url: String, judge: PayPageJudge) -> PayWindowEnd {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url);
        self.open_signal.notify_waiters();
        let action = self
            .actions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(FakeWindowAction::Close);
        match action {
            FakeWindowAction::Navigate(urls) => {
                for next in urls {
                    if !judge.allows(&next) {
                        continue;
                    }
                    if judge.check(next).await {
                        return PayWindowEnd::Done;
                    }
                }
                PayWindowEnd::Closed
            }
            FakeWindowAction::Probe(urls) => {
                let mut seen = self.probed.lock().unwrap_or_else(PoisonError::into_inner);
                for url in urls {
                    let verdict = judge.allows(&url);
                    seen.push((url, verdict));
                }
                PayWindowEnd::Closed
            }
            FakeWindowAction::Close => PayWindowEnd::Closed,
            FakeWindowAction::Fail => PayWindowEnd::Failed,
            FakeWindowAction::HoldUntilClosed => {
                self.close_signal.notified().await;
                PayWindowEnd::Closed
            }
        }
    }

    fn close(&self) {
        self.closes.fetch_add(1, Ordering::SeqCst);
        self.close_signal.notify_waiters();
    }
}
