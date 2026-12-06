use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::watch;

use crate::player::{Player, PlayerWeak};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Clock {
    pub pos: f64,
    pub at: u64,
    pub running: bool,
    pub sent: u64,
    pub dirty: bool,
}

impl Clock {
    pub fn starting(pos: f64) -> Self {
        Self {
            pos,
            at: now_ms(),
            running: false,
            sent: 0,
            dirty: true,
        }
    }

    pub fn position(&self, playing: bool, rate: f64, now: u64) -> f64 {
        if playing && self.running {
            self.pos + now.saturating_sub(self.at) as f64 / 1000.0 * rate
        } else {
            self.pos
        }
    }

    pub fn place(&mut self, pos: f64, now: u64) {
        self.pos = pos;
        self.at = now;
        self.dirty = true;
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

impl Player {
    pub fn set_clock(&self, pos: f64, running: bool) {
        if !pos.is_finite() {
            return;
        }
        let mut state = self.state();
        let now = now_ms();
        state.clock.place(pos.max(0.0), now);
        state.clock.running = running;
        self.notify_clock(&state);
        self.send_clock(&mut state, now);
    }

    pub fn tick(&self, pos: f64) {
        if !pos.is_finite() {
            return;
        }
        let mut state = self.state();
        let now = now_ms();
        let was_running = state.clock.running;
        let resync = self.0.timing.resync.as_millis() as u64;
        let due = !was_running || now.saturating_sub(state.clock.sent) >= resync;
        state.clock.pos = pos.max(0.0);
        state.clock.at = now;
        state.clock.running = true;
        state.clock.dirty |= due;
        if !was_running {
            self.notify_clock(&state);
        }
        self.send_clock(&mut state, now);
    }

    pub(crate) fn flush_clock(&self) {
        let mut state = self.state();
        if !state.clock.dirty && !(state.playing && state.clock.running) {
            return;
        }
        let now = now_ms();
        if state.playing && state.clock.running {
            let pos = state.clock.position(state.playing, state.rate, now);
            state.clock.place(pos, now);
        }
        self.send_clock(&mut state, now);
    }

    pub fn set_audible_from(&self, secs: f64) {
        if secs.is_finite() {
            self.state().audible_from = secs.max(0.0);
        }
    }

    pub fn position(&self) -> f64 {
        self.read(|state| state.position())
    }
}

pub(crate) async fn watch_drawing(weak: PlayerWeak, mut drawing: watch::Receiver<bool>) {
    let _ = *drawing.borrow_and_update();
    loop {
        if drawing.changed().await.is_err() {
            return;
        }
        if *drawing.borrow_and_update() {
            let Some(player) = weak.upgrade() else {
                return;
            };
            player.flush_clock();
        }
    }
}
