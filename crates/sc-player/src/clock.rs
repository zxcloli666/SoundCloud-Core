use std::time::{SystemTime, UNIX_EPOCH};

use crate::player::Player;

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
        self.send_clock(&mut state, now);
    }

    pub fn tick(&self, pos: f64) {
        if !pos.is_finite() {
            return;
        }
        let mut state = self.state();
        let now = now_ms();
        let resync = self.0.timing.resync.as_millis() as u64;
        let due = !state.clock.running || now.saturating_sub(state.clock.sent) >= resync;
        state.clock.pos = pos.max(0.0);
        state.clock.at = now;
        state.clock.running = true;
        state.clock.dirty |= due;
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
