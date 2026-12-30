use sc_audio::Event;
use sc_scrobble::Playback;

use super::Deck;

impl Deck {
    pub(crate) fn on_engine(&mut self, event: Event) {
        match event {
            Event::Loaded { .. } => self.awaiting_engine = false,
            Event::Playing | Event::Paused => self.sync_clock(),
            Event::Seeked { position } => {
                self.pos = position;
                self.sync_clock();
            }
            Event::LeadSkipped { target } => {
                self.kit.player.set_audible_from(target);
                self.pos = target;
                self.sync_clock();
            }
            Event::Ended { silence_skipped } => self.on_ended(silence_skipped),
            Event::Error { message } => self.on_engine_error(message),
            _ => {}
        }
    }

    pub(crate) fn on_tick(&mut self) {
        if let Some(pos) = self.current.as_ref().and_then(|current| {
            current
                .pending_seek
                .filter(|_| self.kit.cache.get_cache_entry(&current.file.urn).is_some())
        }) {
            if let Some(current) = &mut self.current {
                current.pending_seek = None;
            }
            self.reload(pos);
            return;
        }
        let Some(seq) = self
            .current
            .as_ref()
            .filter(|current| !current.ended && self.kit.engine.has_track())
            .map(|current| current.seq)
        else {
            return;
        };
        if self.awaiting_engine {
            return;
        }
        let engine = &self.kit.engine;
        let pos = engine.position();
        let audible = engine.is_playing();
        let wanted = self.kit.player.read(|state| state.playing);
        if self.loading.is_none() {
            if engine.is_buffering() && wanted {
                if self.watchdog.deadline.is_none() {
                    self.watchdog.arm(self.stuck_after());
                }
            } else if self.watchdog.deadline.is_some() {
                self.watchdog.disarm();
            }
        }
        self.pos = pos;
        if audible {
            self.kit.player.tick_for(pos, seq, self.seek_seq);
        }
        if audible || !wanted {
            self.meter.tick(
                pos,
                self.mono_ms(),
                engine.playback_rate(),
                audible && wanted,
            );
        }
        self.scrobble_playback();
        self.check_crossfade();
        self.check_trim_end();
    }

    fn check_trim_end(&mut self) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|current| !current.ended)
            .cloned()
        else {
            return;
        };
        let player = self.kit.player.clone();
        if player.has_start_gate() {
            return;
        }
        let (playing, ab_active, repeat) =
            player.read(|state| (state.playing, state.ab_loop.is_some(), state.queue.repeat));
        if !playing || ab_active {
            return;
        }
        let Some(trim) =
            super::trim::resolve_trim(&self.settings, false, &current.track.urn, current.duration)
        else {
            return;
        };
        let Some(end) = trim.end else {
            return;
        };
        if self.pos < end {
            return;
        }
        if repeat == crate::types::RepeatMode::One {
            player.seek(trim.start);
            return;
        }
        self.kit.engine.pause();
        self.on_ended(true);
    }

    pub(crate) fn mono_ms(&self) -> u64 {
        self.born.elapsed().as_millis() as u64
    }

    pub(crate) fn mark_listened(&mut self, playing: bool) {
        let rate = self.kit.engine.playback_rate();
        let at = self.mono_ms();
        self.meter.tick(self.pos, at, rate, playing);
    }

    pub(crate) fn scrobble_playback(&self) {
        let (Some(scrobbler), Some(current)) = (&self.scrobbler, &self.current) else {
            return;
        };
        scrobbler.playback(Playback {
            position: self.pos,
            playing: self.kit.engine.is_playing(),
            duration: current.duration,
        });
    }

    pub(crate) fn sync_clock(&self) {
        if let Some(current) = self.current.as_ref().filter(|current| !current.ended)
            && !self.awaiting_engine
        {
            let sample = self.kit.engine.clock_sample();
            self.kit.player.set_clock_for(
                sample.pos,
                sample.playing,
                sample.at_ms,
                current.seq,
                self.seek_seq,
            );
        }
    }

    pub(crate) fn align_clock_start(&self) {
        if let Some(current) = self.current.as_ref().filter(|current| !current.ended)
            && !self.awaiting_engine
        {
            let sample = self.kit.engine.clock_sample();
            self.kit.player.align_clock_start_for(
                sample.pos,
                sample.playing,
                sample.at_ms,
                current.seq,
                self.seek_seq,
            );
        }
    }
}
