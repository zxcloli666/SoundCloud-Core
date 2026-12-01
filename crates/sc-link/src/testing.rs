use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::{Notify, oneshot};

use crate::clock::Clock;
use crate::ctx::locked;

#[derive(Clone)]
pub struct HeldClock(Arc<Held>);

struct Held {
    state: Mutex<State>,
    arrived: Notify,
}

struct State {
    now: u64,
    sleepers: Vec<(u64, oneshot::Sender<()>)>,
}

impl HeldClock {
    pub fn new(now_ms: u64) -> Self {
        Self(Arc::new(Held {
            state: Mutex::new(State {
                now: now_ms,
                sleepers: Vec::new(),
            }),
            arrived: Notify::new(),
        }))
    }

    pub fn now(&self) -> u64 {
        locked(&self.0.state).now
    }

    pub fn sleepers(&self) -> usize {
        let mut state = locked(&self.0.state);
        state.sleepers.retain(|(_, wake)| !wake.is_closed());
        state.sleepers.len()
    }

    pub fn advance(&self, ms: u64) {
        let mut state = locked(&self.0.state);
        state.now += ms;
        wake_due(&mut state);
    }

    pub async fn fire(&self) -> u64 {
        loop {
            let notified = self.0.arrived.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = locked(&self.0.state);
                state.sleepers.retain(|(_, wake)| !wake.is_closed());
                let next = state.sleepers.iter().map(|(at, _)| *at).min();
                if let Some(at) = next {
                    state.now = state.now.max(at);
                    wake_due(&mut state);
                    return state.now;
                }
            }
            notified.await;
        }
    }
}

fn wake_due(state: &mut State) {
    let now = state.now;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.sleepers)
        .into_iter()
        .partition(|(at, _)| *at <= now);
    state.sleepers = later;
    for (_, wake) in due {
        let _ = wake.send(());
    }
}

#[async_trait]
impl Clock for HeldClock {
    fn now_ms(&self) -> u64 {
        self.now()
    }

    async fn sleep(&self, ms: u64) {
        let (wake, woken) = oneshot::channel();
        {
            let mut state = locked(&self.0.state);
            let at = state.now + ms;
            state.sleepers.push((at, wake));
        }
        self.0.arrived.notify_waiters();
        let _ = woken.await;
    }
}
