use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::types::RoomPlaybackStatus;
use crate::wire::WirePlayback;

pub const SAMPLE_LIMIT: usize = 8;

#[derive(Clone, Default)]
pub enum WallClock {
    #[default]
    System,
    Held(Arc<AtomicI64>),
    Custom(Arc<dyn Fn() -> i64 + Send + Sync>),
}

impl WallClock {
    pub fn held(now_ms: i64) -> Self {
        Self::Held(Arc::new(AtomicI64::new(now_ms)))
    }

    pub fn custom(now: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        Self::Custom(Arc::new(now))
    }

    pub fn now_ms(&self) -> i64 {
        match self {
            Self::System => system_now_ms(),
            Self::Held(clock) => clock.load(Ordering::SeqCst),
            Self::Custom(now) => now(),
        }
    }

    pub fn advance(&self, delta_ms: i64) {
        if let Self::Held(clock) = self {
            clock.fetch_add(delta_ms, Ordering::SeqCst);
        }
    }

    pub fn set(&self, now_ms: i64) {
        if let Self::Held(clock) = self {
            clock.store(now_ms, Ordering::SeqCst);
        }
    }
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockSample {
    pub offset: f64,
    pub rtt: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ClockCalibrator {
    samples: VecDeque<ClockSample>,
}

impl ClockCalibrator {
    pub fn reset(&mut self) {
        self.samples.clear();
    }

    pub fn record(&mut self, sent_ms: i64, received_ms: i64, server_now_ms: i64) -> ClockSample {
        let sample = clock_sample(sent_ms, received_ms, server_now_ms);
        if self.samples.len() == SAMPLE_LIMIT {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        sample
    }

    pub fn best(&self) -> Option<ClockSample> {
        let mut best: Option<ClockSample> = None;
        for &sample in &self.samples {
            if best.is_none_or(|current| sample.rtt < current.rtt) {
                best = Some(sample);
            }
        }
        best
    }

    pub fn best_offset(&self) -> f64 {
        self.best().map_or(0.0, |sample| sample.offset)
    }

    pub fn one_way_delay(&self) -> f64 {
        self.best().map_or(0.0, |sample| sample.rtt / 2.0)
    }

    pub fn server_time(&self, local_ms: i64) -> f64 {
        local_ms as f64 + self.best_offset()
    }
}

pub fn clock_sample(sent_ms: i64, received_ms: i64, server_now_ms: i64) -> ClockSample {
    let rtt = (received_ms - sent_ms).max(0) as f64;
    let mid = (sent_ms as f64 + received_ms as f64) / 2.0;
    ClockSample {
        rtt,
        offset: server_now_ms as f64 - mid,
    }
}

pub fn position_at(playback: &WirePlayback, server_time_ms: f64) -> f64 {
    if playback.status != RoomPlaybackStatus::Playing {
        return playback.position_ms as f64;
    }
    playback.position_ms as f64 + (server_time_ms - playback.at as f64) * playback.rate
}
