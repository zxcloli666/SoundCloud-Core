use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::watch;

use crate::player::{Player, PlayerWeak};

const DRIFT_DEADBAND_SECS: f64 = 0.015;
const DRIFT_SETTLE_SECS: f64 = 0.003;
const DRIFT_SNAP_SECS: f64 = 1.5;
const CATCHUP_MAX_FACTOR: f64 = 0.05;
const CATCHUP_GAIN: f64 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Clock {
    pub pos: f64,
    pub at: u64,
    pub running: bool,
    pub sent: u64,
    pub dirty: bool,
    pub catchup: f64,
}

impl Clock {
    pub fn starting(pos: f64) -> Self {
        Self {
            pos,
            at: now_ms(),
            running: false,
            sent: 0,
            dirty: true,
            catchup: 0.0,
        }
    }

    pub fn rate(&self, effective: f64) -> f64 {
        (effective * (1.0 + self.catchup)).max(0.01)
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
        self.catchup = 0.0;
        self.dirty = true;
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

pub(crate) fn utc_rfc3339(at_ms: u64) -> String {
    let secs = at_ms / 1000;
    let millis = at_ms % 1000;
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

impl Player {
    pub fn set_clock(&self, pos: f64, running: bool) {
        self.set_clock_at(pos, running, now_ms());
    }

    pub fn set_clock_at(&self, pos: f64, running: bool, at_ms: u64) {
        self.write_clock_at(pos, running, at_ms, None);
    }

    pub(crate) fn set_clock_for(
        &self,
        pos: f64,
        running: bool,
        at_ms: u64,
        play_seq: u64,
        seek_seq: u64,
    ) {
        self.write_clock_at(pos, running, at_ms, Some((play_seq, seek_seq)));
    }

    fn write_clock_at(&self, pos: f64, running: bool, at_ms: u64, expected: Option<(u64, u64)>) {
        if !pos.is_finite() {
            return;
        }
        let mut state = self.state();
        if expected.is_some_and(|(play, seek)| state.play_seq != play || state.seek_seq != seek) {
            return;
        }
        let now = now_ms();
        state.clock.place(pos.max(0.0), at_ms);
        state.clock.running = running;
        self.notify_clock(&state);
        self.send_clock(&mut state, now);
    }

    pub fn align_clock_start(&self, pos: f64, running: bool, at_ms: u64) {
        self.write_align_clock_start(pos, running, at_ms, None);
    }

    pub(crate) fn align_clock_start_for(
        &self,
        pos: f64,
        running: bool,
        at_ms: u64,
        play_seq: u64,
        seek_seq: u64,
    ) {
        self.write_align_clock_start(pos, running, at_ms, Some((play_seq, seek_seq)));
    }

    fn write_align_clock_start(
        &self,
        pos: f64,
        running: bool,
        at_ms: u64,
        expected: Option<(u64, u64)>,
    ) {
        if !pos.is_finite() || !running {
            return;
        }
        let pos = pos.max(0.0);
        let mut state = self.state();
        if expected.is_some_and(|(play, seek)| state.play_seq != play || state.seek_seq != seek) {
            return;
        }
        if !state.playing || !state.clock.running {
            return;
        }
        let now = now_ms();
        let cur_rate = state.clock_rate();
        let predicted = state.clock.position(true, cur_rate, now);
        let next_rate = state.effective_rate();
        let next_drawn = pos + now.saturating_sub(at_ms) as f64 / 1000.0 * next_rate;
        if next_drawn + 1e-6 < predicted {
            return;
        }
        state.clock.place(pos, at_ms);
        self.notify_clock(&state);
        self.send_clock(&mut state, now);
    }

    pub fn tick(&self, pos: f64) {
        self.write_tick(pos, None);
    }

    pub(crate) fn tick_for(&self, pos: f64, play_seq: u64, seek_seq: u64) {
        self.write_tick(pos, Some((play_seq, seek_seq)));
    }

    fn write_tick(&self, pos: f64, expected: Option<(u64, u64)>) {
        if !pos.is_finite() {
            return;
        }
        let pos = pos.max(0.0);
        let mut state = self.state();
        if expected.is_some_and(|(play, seek)| state.play_seq != play || state.seek_seq != seek) {
            return;
        }
        if !state.playing {
            return;
        }
        let now = now_ms();
        if !state.clock.running {
            state.clock.place(pos, now);
            state.clock.running = true;
            self.notify_clock(&state);
            self.send_clock(&mut state, now);
            return;
        }
        if now < state.clock.at {
            return;
        }
        let cur_rate = state.clock_rate();
        let predicted = state.clock.position(state.playing, cur_rate, now);
        let drift = pos - predicted;
        if drift.abs() >= DRIFT_SNAP_SECS {
            state.clock.place(pos, now);
            self.notify_clock(&state);
            self.send_clock(&mut state, now);
            return;
        }
        if state.clock.catchup != 0.0 {
            let settled = drift.abs() <= DRIFT_SETTLE_SECS
                || (state.clock.catchup > 0.0 && drift < 0.0)
                || (state.clock.catchup < 0.0 && drift > 0.0);
            if settled {
                state.clock.place(predicted, now);
                self.notify_clock(&state);
                self.send_clock(&mut state, now);
            }
            return;
        }
        let resync = self.0.timing.resync.as_millis() as u64;
        if drift.abs() < DRIFT_DEADBAND_SECS || now.saturating_sub(state.clock.sent) < resync {
            return;
        }
        let adjust = (drift * CATCHUP_GAIN).clamp(-CATCHUP_MAX_FACTOR, CATCHUP_MAX_FACTOR);
        state.clock.pos = predicted;
        state.clock.at = now;
        state.clock.catchup = adjust;
        state.clock.dirty = true;
        self.notify_clock(&state);
        self.send_clock(&mut state, now);
    }

    pub(crate) fn flush_clock(&self) {
        let mut state = self.state();
        if !state.clock.dirty && !(state.playing && state.clock.running) {
            return;
        }
        let now = now_ms();
        if state.playing && state.clock.running && now > state.clock.at {
            let pos = state.clock.position(state.playing, state.clock_rate(), now);
            state.clock.pos = pos;
            state.clock.at = now;
            state.clock.dirty = true;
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
