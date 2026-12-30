use sc_audio::{Crossfade, Curve};
use sc_settings::CrossfadeCurve;

use super::Deck;
use crate::types::{Action, RepeatMode};

const LEAD_SEC: f64 = 0.5;

impl Deck {
    pub(crate) fn check_crossfade(&mut self) {
        let length = f64::from(self.settings.crossfade_sec);
        let Some(current) = &self.current else {
            return;
        };
        if length <= 0.0 || current.ended || self.crossfade_checked == current.epoch {
            return;
        }
        let trim = super::trim::resolve_trim(
            &self.settings,
            self.kit.player.has_start_gate(),
            &current.track.urn,
            current.duration,
        );
        let effective_start = trim.map_or(0.0, |trim| trim.start);
        let effective_end = trim.and_then(|trim| trim.end).unwrap_or(current.duration);
        if effective_end - effective_start <= length * 2.0
            || self.pos < effective_end - length - LEAD_SEC
        {
            return;
        }
        let urn = current.track.urn.clone();
        let player = self.kit.player.clone();
        if !self.can_crossfade() {
            return;
        }
        let Some(next) = player.upcoming() else {
            return;
        };
        let file = self.file_for(&next);
        if self.kit.cache.get_cache_entry(&file.urn).is_none() {
            return;
        }
        self.crossfade_checked = current.epoch;
        let seq = player.read(|state| state.play_seq);
        let crossfade = Crossfade {
            ms: (length * 1000.0) as u64,
            curve: curve_of(self.settings.crossfade_curve),
        };
        tracing::info!(from = %urn, to = %next.urn, "[Deck] crossfade");
        self.record_full_play(true);
        self.ended = Some(urn);
        self.crossfade = Some((seq + 1, crossfade));
        self.kit.engine.prepare_crossfade();
        player.advance();
        if player.read(|state| state.play_seq) == seq {
            self.crossfade = None;
            self.ended = None;
            self.kit.engine.cancel_crossfade_prepare();
        }
    }

    fn can_crossfade(&self) -> bool {
        let player = &self.kit.player;
        let fits = player.read(|state| {
            state.playing && state.queue.repeat != RepeatMode::One && state.ab_loop.is_none()
        });
        if player.sleep_holds_track_end() {
            return false;
        }
        let gated = !player.has_start_gate() || player.room_crossfade();
        fits && gated && player.allowed(Action::Advance)
    }
}

pub(crate) fn curve_of(curve: CrossfadeCurve) -> Curve {
    match curve {
        CrossfadeCurve::EqualPower => Curve::EqualPower,
        CrossfadeCurve::Linear => Curve::Linear,
        CrossfadeCurve::Smooth => Curve::Smooth,
    }
}
