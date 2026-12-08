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
            Event::Error { message } => tracing::warn!("[Deck] engine: {message}"),
            _ => {}
        }
    }

    pub(crate) fn on_tick(&mut self) {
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
        self.pos = pos;
        if audible {
            self.kit.player.tick_for(pos, seq, self.seek_seq);
        }
        let wanted = self.kit.player.read(|state| state.playing);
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
