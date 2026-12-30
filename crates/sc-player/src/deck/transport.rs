use std::sync::atomic::Ordering;

use crate::autopilot::is_local;
use crate::event::{PlayerEvent, TrackStart};
use crate::types::{AbLoop, PitchMode};

use super::Deck;
use super::copy::length;
use super::load::Plan;
use super::notice::PlayerDeck;

impl Deck {
    pub(crate) fn on_player(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::Track(start) => self.on_track(start),
            PlayerEvent::Playing(playing) => self.on_playing(playing),
            PlayerEvent::Seek(pos) => self.on_seek(pos, true),
            PlayerEvent::Align(pos) => self.on_seek(pos, false),
            PlayerEvent::Volume(_) | PlayerEvent::Fade(_) => self.push_volume(),
            PlayerEvent::Speed { .. } | PlayerEvent::Nudge(_) => self.push_speed(),
            PlayerEvent::AbLoop(ab) => self.push_ab(ab),
            PlayerEvent::DropCopy => self.on_drop_copy(),
            PlayerEvent::Replay => self.on_replay(),
            PlayerEvent::Clear => self.on_clear(),
            PlayerEvent::Ended(_) => {}
        }
    }

    pub(crate) fn resync(&mut self, seek_seq: u64) {
        self.seek_seq = seek_seq;
        let (track, seq, start, playing) = self.kit.player.read(|state| {
            (
                state.current.clone(),
                state.play_seq,
                state.start,
                state.playing,
            )
        });
        let known = match (&self.loading, &self.current) {
            (Some(loading), _) => Some(loading.plan.seq),
            (None, Some(current)) => Some(current.seq),
            (None, None) => None,
        };
        if track.is_none() && (self.current.is_some() || self.loading.is_some()) {
            self.on_clear();
            return;
        }
        if let Some(track) = track
            && known.is_some_and(|known| known != seq)
        {
            self.on_track(TrackStart {
                track,
                play_seq: seq,
                start,
                playing,
                fresh: true,
            });
            return;
        }
        self.push_knobs();
        if self.current.is_some() && self.kit.engine.is_playing() != playing {
            self.on_playing(playing);
        }
    }

    pub(crate) fn push_knobs(&self) {
        let ab = self.kit.player.read(|state| state.ab_loop);
        self.push_volume();
        self.push_speed();
        self.push_ab(ab);
    }

    fn push_volume(&self) {
        let (volume, fade) = self.kit.player.read(|state| (state.volume, state.fade));
        self.kit.engine.set_volume(gain(volume) * fade);
    }

    fn on_playing(&mut self, playing: bool) {
        if !playing {
            self.kit.engine.pause();
            if self.loading.is_none() {
                self.watchdog.disarm();
            }
            if let Some(report) = self.meter.snapshot() {
                self.send_listened(report);
            }
            self.scrobble_playback();
            return;
        }
        let live = self
            .current
            .as_ref()
            .is_some_and(|current| !current.ended && self.kit.engine.has_track());
        if live {
            self.kit.engine.play();
            self.scrobble_playback();
        } else if self.loading.is_none() {
            self.restart();
        }
    }

    fn restart(&mut self) {
        let player = &self.kit.player;
        let (track, seq) = player.read(|state| (state.current.clone(), state.play_seq));
        let Some(track) = track else {
            return;
        };
        let ended = self.current.as_ref().is_some_and(|current| current.ended);
        let start = if ended {
            let duration = self
                .current
                .as_ref()
                .map_or_else(|| f64::from(length(&track)) / 1000.0, |c| c.duration);
            super::trim::trim_start_for(
                &self.settings,
                player.has_start_gate(),
                &track.urn,
                duration,
            )
        } else {
            player.position()
        };
        self.begin_load(
            Plan {
                track,
                file: None,
                start,
                seq,
                fresh: true,
            },
            None,
        );
    }

    fn on_seek(&mut self, pos: f64, record: bool) {
        self.seek_seq += 1;
        if let Some(loading) = &mut self.loading {
            loading.sought = Some(pos);
            let urn = loading.plan.track.urn.clone();
            if record {
                self.note_seek(&urn, self.pos, pos);
            }
            return;
        }
        let Some(current) = &self.current else {
            return;
        };
        let seq = current.seq;
        let current_track = current.track.urn.clone();
        let current_file = current.file.urn.clone();
        if current.ended || !self.kit.engine.has_track() {
            self.reload(pos);
            return;
        }
        if record {
            self.note_seek(&current_track, self.pos, pos);
        }
        let at = self.mono_ms();
        self.meter.rebase(pos, at);
        if !self.kit.player.read(|state| state.playing) && self.kit.engine.is_playing() {
            self.kit.engine.pause();
        }
        let playing = self.kit.engine.is_playing();
        let at = if playing {
            crate::clock::now_ms().saturating_add(self.kit.engine.output_latency_ms())
        } else {
            crate::clock::now_ms()
        };
        self.kit
            .player
            .set_clock_for(pos, playing, at, seq, self.seek_seq);
        if let Err(error) = self.kit.engine.seek(pos) {
            if !is_local(&current_track) {
                if self.kit.cache.get_cache_entry(&current_file).is_some() {
                    tracing::info!(urn = %current_file, pos, "[Deck] reloading cached file to seek");
                    self.reload(pos);
                    return;
                }
                if let Some(current) = &mut self.current {
                    current.pending_seek = Some(pos);
                }
            }
            tracing::warn!("[Deck] {error}");
            self.sync_clock();
        } else if let Some(current) = &mut self.current {
            current.pending_seek = None;
        }
        self.pos = pos;
    }

    fn on_drop_copy(&mut self) {
        let copy = self
            .current
            .as_ref()
            .filter(|current| current.file.urn != current.track.urn)
            .cloned();
        let Some(current) = copy else {
            return;
        };
        let pos = self.pos;
        self.begin_load(
            Plan {
                track: current.track.clone(),
                file: Some(current.track),
                start: pos,
                seq: current.seq,
                fresh: false,
            },
            None,
        );
    }

    fn on_replay(&mut self) {
        if self.loading.is_none() {
            self.restart();
        }
    }

    pub(crate) fn cancel_load(&mut self) {
        let Some(loading) = self.loading.take() else {
            return;
        };
        let file = loading.file;
        tracing::info!(urn = %loading.plan.track.urn, file = %file.urn, "[Deck] load cancelled");
        self.kit.epoch.fetch_add(1, Ordering::SeqCst);
        self.kit.engine.stop();
        self.awaiting_engine = false;
        self.watchdog.disarm();
        self.kit.player.set_transport(None, None);
        self.show(PlayerDeck {
            copy: file.urn != loading.plan.track.urn,
            duration: Some(f64::from(length(&file)) / 1000.0),
            file: Some(file.urn.clone()),
            loading: false,
        });
        self.kit.player.room_set_playing(false);
    }

    fn push_speed(&self) {
        let (rate, mode, pitch) = self
            .kit
            .player
            .read(|state| (state.rate, state.pitch_mode, state.pitch));
        let nudge = self.kit.player.rate_nudge();
        let effective = rate * nudge;
        let ratio = match mode {
            PitchMode::Manual => 2f64.powf(pitch / 12.0) / effective,
            PitchMode::Auto if (nudge - 1.0).abs() > 0.0005 => 1.0 / nudge,
            PitchMode::Auto => 1.0,
        };
        self.kit.engine.set_pitch(ratio);
        self.kit.engine.set_rate(effective);
    }

    fn push_ab(&self, ab: Option<AbLoop>) {
        match ab.and_then(|ab| ab.b.map(|b| (ab.a, b))) {
            Some((a, b)) => self.kit.engine.set_ab_loop(Some(a), Some(b)),
            None => self.kit.engine.set_ab_loop(None, None),
        }
    }
}

pub(crate) fn gain(volume: u32) -> f64 {
    let level = f64::from(volume) / 100.0;
    if level < 1.0 { level * level } else { level }
}
