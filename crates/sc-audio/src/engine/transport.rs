use std::sync::atomic::Ordering;
use std::time::Duration;

use super::Engine;
use crate::crossfade;
use crate::error::Error;
use crate::event::Event;
use crate::output::Command;

impl Engine {
    pub fn play(&self) {
        let core = &self.core;
        if core.device_error.load(Ordering::Relaxed) {
            core.commands.send(Command::Reconnect).ok();
        }
        if let Ok(slot) = core.player.try_lock()
            && let Some(player) = slot.as_ref()
        {
            player.play();
        }
        crossfade::set_paused(core, false);
        if self.has_track() {
            core.emit(Event::Playing);
        }
    }

    pub fn pause(&self) {
        let core = &self.core;
        if let Ok(slot) = core.player.try_lock()
            && let Some(player) = slot.as_ref()
        {
            player.pause();
        }
        crossfade::set_paused(core, true);
        if self.has_track() {
            core.emit(Event::Paused);
        }
    }

    pub fn stop(&self) {
        let core = &self.core;
        core.has_track.store(false, Ordering::Relaxed);
        core.load_gen.fetch_add(1, Ordering::Relaxed);
        crossfade::finish(core);
        if let Ok(mut slot) = core.player.try_lock()
            && let Some(old) = slot.take()
        {
            old.stop();
        }
        if let Ok(mut bytes) = core.source_bytes.try_lock() {
            *bytes = None;
        }
        core.emit(Event::Stopped);
    }

    pub fn seek(&self, position: f64) -> Result<(), Error> {
        self.suppress_ended();
        crossfade::finish(&self.core);
        self.seek_to(position)?;
        self.core.emit(Event::Seeked { position });
        Ok(())
    }

    pub(super) fn seek_to(&self, position: f64) -> Result<(), Error> {
        let core = &self.core;
        let (rate, output_target, was_paused) = {
            let slot = core.player.lock().unwrap();
            let rate = core.current_rate();
            let output_target = (position / rate).max(0.0);
            if let Some(player) = slot.as_ref()
                && !player.empty()
                && player
                    .try_seek(Duration::from_secs_f64(output_target))
                    .is_ok()
            {
                core.ended_notified.store(false, Ordering::Relaxed);
                core.set_pos_anchor(position, output_target);
                return Ok(());
            }
            (
                rate,
                output_target,
                slot.as_ref().is_some_and(|player| player.is_paused()),
            )
        };

        let Some(bytes) = core.source_bytes.lock().unwrap().clone() else {
            return Err(Error::NoTrack);
        };
        let next = self.paused_player(&bytes, *core.volume.lock().unwrap())?;
        next.set_speed(rate as f32);
        if position > 0.0 {
            next.try_seek(Duration::from_secs_f64(output_target))
                .map_err(|error| Error::Seek {
                    position,
                    message: error.to_string(),
                })?;
        }
        self.swap_player(next, was_paused, core.main_volume());
        core.set_pos_anchor(position, output_target);
        core.ended_notified.store(false, Ordering::Relaxed);
        Ok(())
    }
}
