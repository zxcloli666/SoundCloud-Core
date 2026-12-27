use super::Deck;
use super::copy::length;
use super::load::Current;
use super::notice::NoticeKind;
use super::text::clean_error;
use crate::autopilot::is_local;
use crate::types::{AbLoop, Action};

const PREVIEW_SEC: f64 = 30.0;
const PREVIEW_SLACK_SEC: f64 = 2.0;
const EARLY_END_MIN_SEC: f64 = 30.0;
const EARLY_END_SLACK_SEC: f64 = 4.0;
const EARLY_END_SLACK_RATIO: f64 = 0.04;

impl Deck {
    pub(crate) fn on_ended(&mut self, silence_skipped: bool) {
        if self.loading.is_some() || self.awaiting_engine {
            return;
        }
        let Some(current) = self.current.clone().filter(|current| !current.ended) else {
            return;
        };
        self.pos = self.pos.max(self.kit.engine.position());
        let playing = self.kit.player.read(|state| state.playing);
        self.mark_listened(playing);
        self.flush_listened();
        if !silence_skipped && self.heal_early_end(&current) {
            return;
        }
        self.record_full_play(silence_skipped);
        self.ended = Some(current.track.urn.clone());
        if let Some(current) = &mut self.current {
            current.ended = true;
        }
        tracing::info!(urn = %current.track.urn, pos = self.pos, "[Deck] track ended");
        let player = self.kit.player.clone();
        if player.sleep_track_ended() {
            return;
        }
        if !player.allowed(Action::Advance) {
            return;
        }
        match player.read(|state| state.ab_loop) {
            Some(AbLoop { a, b: Some(_) }) => self.reload(a),
            _ => player.advance(),
        }
    }

    fn heal_early_end(&mut self, current: &Current) -> bool {
        if is_local(&current.track.urn) || current.accepted_short {
            return false;
        }
        if self.kit.player.read(|state| state.ab_loop.is_some()) {
            return false;
        }
        let pos = self.pos;
        if (pos - PREVIEW_SEC).abs() < PREVIEW_SLACK_SEC {
            return false;
        }
        let expected = current
            .duration
            .max(f64::from(length(&current.file)) / 1000.0);
        if expected < EARLY_END_MIN_SEC {
            return false;
        }
        let slack = EARLY_END_SLACK_SEC.max(expected * EARLY_END_SLACK_RATIO);
        if pos >= expected - slack {
            return false;
        }
        let urn = current.file.urn.clone();
        if !self.healed.insert(urn.clone()) {
            tracing::warn!(%urn, "[Deck] ended early again at {pos:.1}s");
            self.notice(NoticeKind::FileDamaged, &current.track, None);
            return false;
        }
        tracing::warn!(%urn, "[Deck] ended at {pos:.1}s of {expected:.0}s, fetching the file again");
        self.kit.cache.remove_cached(&urn);
        self.reload((pos - 1.0).max(0.0));
        true
    }

    pub(crate) fn on_engine_error(&mut self, message: String) {
        tracing::warn!("[Deck] engine: {message}");
        if self.loading.is_some() || self.awaiting_engine {
            return;
        }
        let Some(current) = self.current.clone().filter(|current| !current.ended) else {
            return;
        };
        if is_local(&current.track.urn) {
            return;
        }
        self.pos = self.pos.max(self.kit.engine.position());
        let urn = current.file.urn.clone();
        if self.healed.insert(urn.clone()) {
            tracing::warn!(%urn, pos = self.pos, "[Deck] stream failed mid-playback, reloading");
            self.kit.cache.remove_cached(&urn);
            self.reload((self.pos - 1.0).max(0.0));
            return;
        }
        if let Some(current) = &mut self.current {
            current.ended = true;
        }
        self.notice(NoticeKind::LoadError, &current.track, clean_error(&message));
        if !self.skip_unloadable(&current.track, false) {
            self.kit.player.room_set_playing(false);
        }
    }
}
