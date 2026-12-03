use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rodio::Player;
use tokio::task;

use super::Engine;
use super::clock::now_ms;
use crate::crossfade::{self, Crossfade};
use crate::decode::{AnalysisCache, Bytes, Input, create_player, resolve_gain_checked};
use crate::error::Error;
use crate::event::Event;
use crate::silence;
use crate::sound::Sound;

const ENDED_SUPPRESS_MS: u64 = 1200;
const STALL_SUPPRESS_MS: u64 = 4_000;

#[derive(Clone, Debug, Default)]
pub struct LoadOptions {
    pub start_paused: bool,
    pub cache_key: Option<String>,
    pub crossfade: Option<Crossfade>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loaded {
    pub duration: Option<f64>,
}

struct Built {
    player: Player,
    duration: Option<f64>,
    gain: f32,
}

impl Engine {
    pub async fn load(&self, input: Input, options: LoadOptions) -> Result<Loaded, Error> {
        let core = &self.core;
        let generation = core.load_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let bytes = input.read().await?;
        self.ensure_current(generation)?;

        let crossfade = options.crossfade.filter(|_| core.is_audible());
        if crossfade.is_none() {
            self.stop_current_player();
        }

        let cache = self.analysis_cache(options.cache_key);
        let (sound, volume) = match crossfade {
            Some(_) => (Sound::new(), 0.0),
            None => (
                core.sound.lock().unwrap().clone(),
                *core.volume.lock().unwrap(),
            ),
        };
        let built = self
            .build(
                generation,
                &bytes,
                volume,
                options.start_paused,
                cache.as_ref(),
                sound.clone(),
            )
            .await?;
        if let Err(error) = self.ensure_current(generation) {
            built.player.stop();
            return Err(error);
        }

        if crossfade.is_some() {
            let mut current = core.sound.lock().unwrap();
            sound.copy_from(&current);
            *current = sound;
        }
        let duration = built.duration;
        let previous = self.commit(bytes, built, cache, volume);
        match (previous, crossfade) {
            (Some(previous), Some(crossfade)) => crossfade::begin(core, previous, crossfade),
            (Some(previous), None) => previous.stop(),
            _ => {}
        }
        silence::scan(core);

        core.emit(Event::Loaded { duration });
        if !options.start_paused {
            core.emit(Event::Playing);
        }
        Ok(Loaded { duration })
    }

    fn ensure_current(&self, generation: u64) -> Result<(), Error> {
        match self.core.load_gen.load(Ordering::Relaxed) == generation {
            true => Ok(()),
            false => Err(Error::Superseded),
        }
    }

    fn analysis_cache(&self, key: Option<String>) -> Option<AnalysisCache> {
        Some(AnalysisCache::new(self.core.cache_dir.clone()?, key?))
    }

    async fn build(
        &self,
        generation: u64,
        bytes: &Bytes,
        volume: f32,
        start_paused: bool,
        cache: Option<&AnalysisCache>,
        sound: Sound,
    ) -> Result<Built, Error> {
        let core = &self.core;
        let weak = Arc::downgrade(core);
        let bytes = bytes.clone();
        let cache = cache.cloned();
        let mixer = core.mixer.lock().unwrap().clone();
        let analyser = core.analyser.clone();
        let normalize = core.normalization_enabled.load(Ordering::Relaxed);
        task::spawn_blocking(move || {
            let still_current = || {
                weak.upgrade()
                    .is_some_and(|core| core.load_gen.load(Ordering::Relaxed) == generation)
            };
            let gain = match normalize {
                true => resolve_gain_checked(&bytes, cache.as_ref(), still_current)?,
                false => 1.0,
            };
            if !still_current() {
                return Err(Error::Superseded);
            }
            let (player, duration) =
                create_player(&bytes, &mixer, volume, gain, start_paused, sound, analyser)?;
            Ok(Built {
                player,
                duration,
                gain,
            })
        })
        .await
        .map_err(|error| Error::Task(error.to_string()))?
    }

    fn commit(
        &self,
        bytes: Bytes,
        built: Built,
        cache: Option<AnalysisCache>,
        volume: f32,
    ) -> Option<Player> {
        let core = &self.core;
        let mut slot = core.player.lock().unwrap();
        self.apply_current_rate(&built.player);
        built.player.set_volume(volume);
        let previous = slot.replace(built.player);
        *core.source_bytes.lock().unwrap() = Some(bytes);
        *core.normalization_gain.lock().unwrap() = built.gain;
        *core.duration.lock().unwrap() = built.duration;
        core.silence.lock().unwrap().start_track(cache);
        core.set_pos_anchor(0.0, 0.0);
        core.has_track.store(true, Ordering::Relaxed);
        core.ended_notified.store(false, Ordering::Relaxed);
        core.device_error.store(false, Ordering::Relaxed);
        previous
    }

    fn apply_current_rate(&self, player: &Player) {
        let rate = *self.core.playback_rate.lock().unwrap();
        if (rate - 1.0).abs() > f32::EPSILON {
            player.set_speed(rate);
        }
    }

    pub(super) fn suppress_ended(&self) {
        self.core
            .suppress_ended_until_ms
            .store(now_ms() + ENDED_SUPPRESS_MS, Ordering::Relaxed);
    }

    pub(super) fn suppress_stall(&self) {
        self.core
            .suppress_stall_until_ms
            .store(now_ms() + STALL_SUPPRESS_MS, Ordering::Relaxed);
    }

    pub(super) fn stop_current_player(&self) {
        self.suppress_ended();
        crossfade::finish(&self.core);
        if let Some(old) = self.core.player.lock().unwrap().take() {
            old.stop();
        }
    }

    pub(super) fn paused_player(&self, bytes: &Bytes, volume: f32) -> Result<Player, Error> {
        let core = &self.core;
        let mixer = core.mixer.lock().unwrap().clone();
        let sound = core.sound.lock().unwrap().clone();
        let gain = match core.normalization_enabled.load(Ordering::Relaxed) {
            true => *core.normalization_gain.lock().unwrap(),
            false => 1.0,
        };
        let (player, _) = create_player(
            bytes,
            &mixer,
            volume,
            gain,
            true,
            sound,
            core.analyser.clone(),
        )?;
        Ok(player)
    }

    pub(super) fn swap_player(&self, next: Player, was_paused: bool, volume: f32) {
        let mut slot = self.core.player.lock().unwrap();
        if let Some(old) = slot.take() {
            old.stop();
        }
        next.set_speed(*self.core.playback_rate.lock().unwrap());
        next.set_volume(volume);
        if !was_paused {
            next.play();
        }
        *slot = Some(next);
    }

    pub(super) fn reload_current_track(&self) -> Result<(), Error> {
        let core = &self.core;
        self.suppress_ended();
        self.suppress_stall();
        crossfade::finish(core);
        let Some(bytes) = core.source_bytes.lock().unwrap().clone() else {
            return Ok(());
        };

        let (rate, source_position, was_paused) = {
            let slot = core.player.lock().unwrap();
            let Some(player) = slot.as_ref() else {
                return Ok(());
            };
            (
                core.current_rate(),
                core.source_pos(player),
                player.is_paused(),
            )
        };

        let volume = *core.volume.lock().unwrap();
        let next = self.paused_player(&bytes, volume)?;
        let output_target = source_position / rate;
        next.set_speed(rate as f32);
        if source_position > 0.0 {
            next.try_seek(Duration::from_secs_f64(output_target)).ok();
        }
        self.swap_player(next, was_paused, volume);
        core.set_pos_anchor(source_position, output_target);
        core.has_track.store(true, Ordering::Relaxed);
        core.ended_notified.store(false, Ordering::Relaxed);
        core.device_error.store(false, Ordering::Relaxed);
        Ok(())
    }
}
