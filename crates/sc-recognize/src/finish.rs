use crate::handle::Recognize;
use crate::history::{now_ms, record_match};
use crate::model::{RecognizeMatch, RecognizeNoticeKind, RecognizePhase};
use crate::ports::CaptureSource;

impl Recognize {
    pub(crate) fn finish_matched(
        &self,
        generation: u64,
        source: CaptureSource,
        result: RecognizeMatch,
    ) {
        {
            let mut active = self.active_guard();
            if active.generation != generation {
                return;
            }
            active.task = None;
            active.push_tx = None;
            active.paused_player = false;
        }

        let mut history = self.0.doc.get();
        let _ = record_match(&mut history, source, result.clone(), now_ms());
        self.0.doc.set(history.clone());
        self.0.history.set(history);

        let caps = self.0.capture.capabilities();
        self.0.state.update(|s| {
            s.phase = RecognizePhase::Matched;
            s.caps = caps;
            s.result = Some(result);
            s.error_code = None;
            s.error_message = None;
        });
    }

    pub(crate) fn finish_no_match(&self, generation: u64) {
        let Some(resume_player) = self.complete_inactive(generation) else {
            return;
        };
        let caps = self.0.capture.capabilities();
        self.0.state.update(|s| {
            s.phase = RecognizePhase::NoMatch;
            s.caps = caps;
            s.result = None;
            s.error_code = None;
            s.error_message = None;
        });
        if resume_player {
            self.0.player.resume();
        }
    }

    pub(crate) fn finish_error(&self, generation: u64, code: &str, i18n_key: &str) {
        let Some(resume_player) = self.complete_inactive(generation) else {
            return;
        };
        let message = self.localize(i18n_key);
        let caps = self.0.capture.capabilities();
        self.0.state.update(|s| {
            s.phase = RecognizePhase::Error;
            s.caps = caps;
            s.result = None;
            s.error_code = Some(code.to_string());
            s.error_message = Some(message.clone());
        });
        self.emit_notice(RecognizeNoticeKind::Error, message);
        if resume_player {
            self.0.player.resume();
        }
    }

    fn complete_inactive(&self, generation: u64) -> Option<bool> {
        let mut active = self.active_guard();
        if active.generation != generation {
            return None;
        }
        active.task = None;
        active.push_tx = None;
        let was_paused = active.paused_player;
        active.paused_player = false;
        Some(was_paused)
    }
}
