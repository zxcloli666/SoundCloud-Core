use std::sync::Arc;

use sc_model::Track;

use crate::clock::{Clock, now_ms};
use crate::queue::{Cleared, Queue};
use crate::sleep::Sleep;
use crate::sound::{RATE_DEFAULT, VOLUME_START, effective_pitch};
use crate::types::{AbLoop, PitchMode, PlaybackQuality, PlaybackSource, SleepKind};

pub(crate) struct State {
    pub queue: Queue,
    pub current: Option<Arc<Track>>,
    pub play_seq: u64,
    pub seek_seq: u64,
    pub start: f64,
    pub playing: bool,
    pub volume: u32,
    pub volume_before_mute: u32,
    pub rate: f64,
    pub rate_nudge: f64,
    pub pitch: f64,
    pub pitch_mode: PitchMode,
    pub ab_loop: Option<AbLoop>,
    pub quality: Option<PlaybackQuality>,
    pub source: Option<PlaybackSource>,
    pub clock: Clock,
    pub audible_from: f64,
    pub cleared: Option<Cleared>,
    pub restored: bool,
    pub sleep: Option<Sleep>,
    pub sleep_id: u64,
    pub fade: f64,
    pub duration: Option<f64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            queue: Queue::default(),
            current: None,
            play_seq: 0,
            seek_seq: 0,
            start: 0.0,
            playing: false,
            volume: VOLUME_START,
            volume_before_mute: VOLUME_START,
            rate: RATE_DEFAULT,
            rate_nudge: 1.0,
            pitch: 0.0,
            pitch_mode: PitchMode::Auto,
            ab_loop: None,
            quality: None,
            source: None,
            clock: Clock::default(),
            audible_from: 0.0,
            cleared: None,
            restored: false,
            sleep: None,
            sleep_id: 0,
            fade: 1.0,
            duration: None,
        }
    }
}

impl State {
    pub fn begin(&mut self, track: Arc<Track>, start: f64) {
        if self.current_urn() != Some(track.urn.as_str()) {
            self.ab_loop = None;
        }
        self.current = Some(track);
        self.play_seq += 1;
        self.start = start;
        self.playing = true;
        self.audible_from = 0.0;
        self.restored = false;
        self.duration = None;
        if self
            .sleep
            .is_some_and(|sleep| sleep.kind == SleepKind::Track)
        {
            self.fade = 1.0;
        }
        self.clock = Clock::starting(start);
    }

    pub fn current_urn(&self) -> Option<&str> {
        self.current.as_ref().map(|track| track.urn.as_str())
    }

    pub fn effective_rate(&self) -> f64 {
        (self.rate * self.rate_nudge).clamp(0.5, 2.0)
    }

    pub fn clock_rate(&self) -> f64 {
        self.clock.rate(self.effective_rate())
    }

    pub fn position(&self) -> f64 {
        self.clock
            .position(self.playing, self.clock_rate(), now_ms())
    }

    pub fn pitch_effective(&self) -> f64 {
        effective_pitch(self.rate, self.pitch_mode, self.pitch)
    }

    pub fn marks(&self) -> Marks {
        Marks {
            play_seq: self.play_seq,
            playing: self.playing,
            volume: self.volume,
            fade: self.fade,
            rate: self.rate,
            effective_rate: self.effective_rate(),
            clock_rate: self.clock_rate(),
            pitch: self.pitch_effective(),
            ab_loop: self.ab_loop,
            rev: self.queue.rev,
            current: self.current.clone(),
        }
    }
}

pub(crate) struct Marks {
    pub play_seq: u64,
    pub playing: bool,
    pub volume: u32,
    pub fade: f64,
    pub rate: f64,
    pub effective_rate: f64,
    pub clock_rate: f64,
    pub pitch: f64,
    pub ab_loop: Option<AbLoop>,
    pub rev: u64,
    pub current: Option<Arc<Track>>,
}
