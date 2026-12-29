use sc_api::Call;
use serde_json::json;
use tokio::time::Instant;

use super::Deck;
use crate::autopilot::is_local;
use crate::taste::{TasteKind, TasteNote};

const FULL_PLAY_MIN_MS: u64 = 30_000;
const SHORT_TRACK_LIMIT_SEC: f64 = 60.0;
pub(crate) const SHORT_TRACK_MIN_MS: u64 = 5_000;
const SHORT_TRACK_SHARE: f64 = 0.5;
const LATE_SKIP_SHARE: f64 = 0.7;
const SEEK_MAX_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const SEEK_REJECTED: [u16; 4] = [400, 404, 415, 422];

pub(crate) fn full_play_threshold_ms(duration_sec: f64, short_min_ms: u64) -> u64 {
    if duration_sec > 0.0 && duration_sec < SHORT_TRACK_LIMIT_SEC {
        ((duration_sec * 1000.0 * SHORT_TRACK_SHARE).round() as u64).max(short_min_ms)
    } else {
        FULL_PLAY_MIN_MS
    }
}

pub(crate) struct PendingSeek {
    urn: String,
    from_ms: u64,
    position_ms: u64,
    pub at: Instant,
}

impl Deck {
    pub(crate) fn account_previous(&self) {
        let Some(current) = &self.current else {
            return;
        };
        if current.ended || self.ended.as_deref() == Some(current.track.urn.as_str()) {
            return;
        }
        let listened_ms = self.meter.listened_ms();
        let threshold_ms =
            full_play_threshold_ms(current.duration, self.kit.player.short_track_min_ms());
        let share = (current.duration > 0.0)
            .then(|| ((listened_ms as f64 / 1000.0) / current.duration).min(1.0));
        if listened_ms < threshold_ms || share.unwrap_or(0.0) < LATE_SKIP_SHARE {
            self.record(TasteKind::Skip, &current.track.urn, share);
        } else {
            self.record_full_play(false);
        }
    }

    pub(crate) fn record_full_play(&self, complete: bool) {
        let Some(current) = &self.current else {
            return;
        };
        let listened_ms = self.meter.listened_ms();
        let actual = (current.duration > 0.0)
            .then(|| (listened_ms as f64 / (current.duration * 1000.0)).min(1.0));
        if self.forward_seek == Some(current.seq)
            && actual.is_some_and(|share| share < LATE_SKIP_SHARE)
        {
            self.record(TasteKind::Skip, &current.track.urn, actual);
            return;
        }
        if listened_ms
            < full_play_threshold_ms(current.duration, self.kit.player.short_track_min_ms())
        {
            return;
        }
        let share = if complete { Some(1.0) } else { actual };
        self.record(TasteKind::FullPlay, &current.track.urn, share);
    }

    pub(crate) fn note_seek(&mut self, urn: &str, from: f64, to: f64) {
        if is_local(urn) || !from.is_finite() || !to.is_finite() {
            return;
        }
        if to > from + 1.0 {
            self.forward_seek = self
                .current
                .as_ref()
                .map(|current| current.seq)
                .or_else(|| self.loading.as_ref().map(|loading| loading.plan.seq));
        }
        if self.seek.as_ref().is_some_and(|seek| seek.urn != urn) {
            self.flush_seek();
        }
        let at = Instant::now() + self.pace.seek_report;
        let position_ms = seek_ms(to);
        match &mut self.seek {
            Some(seek) => {
                seek.position_ms = position_ms;
                seek.at = at;
            }
            None => {
                self.seek = Some(PendingSeek {
                    urn: urn.to_owned(),
                    from_ms: seek_ms(from),
                    position_ms,
                    at,
                });
            }
        }
    }

    pub(crate) fn flush_seek(&mut self) {
        let Some(seek) = self.seek.take() else {
            return;
        };
        if seek.position_ms == seek.from_ms || self.auth.session().user.is_none() {
            return;
        }
        let body = json!({
            "eventType": "seek",
            "scTrackId": seek.urn,
            "positionMs": seek.position_ms,
            "fromMs": seek.from_ms,
            "source": "player",
        });
        self.kit.player.send_taste(
            Call::post("/events")
                .json(&body)
                .quiet()
                .silent(&SEEK_REJECTED),
        );
    }

    fn record(&self, kind: TasteKind, urn: &str, share: Option<f64>) {
        if is_local(urn) {
            return;
        }
        let Some(user) = self.auth.session().user else {
            return;
        };
        let event = match kind {
            TasteKind::Skip => "skip",
            _ => "full_play",
        };
        let share = share
            .filter(|share| share.is_finite())
            .map(|share| share.clamp(0.0, 1.0));
        let mut body = json!({
            "scUserId": user.user.urn,
            "scTrackId": urn,
            "eventType": event,
        });
        if let Some(share) = share {
            body["positionPct"] = json!(share);
        }
        let player = &self.kit.player;
        player.note_taste(TasteNote {
            kind,
            urn: urn.to_owned(),
            share,
        });
        player.send_play_event(body);
    }
}

fn seek_ms(secs: f64) -> u64 {
    (secs * 1000.0).round().clamp(0.0, SEEK_MAX_MS) as u64
}

#[cfg(test)]
mod tests {
    use super::{SHORT_TRACK_MIN_MS, full_play_threshold_ms};

    #[test]
    fn full_play_threshold_handles_long_short_and_unknown_durations() {
        assert_eq!(full_play_threshold_ms(0.0, SHORT_TRACK_MIN_MS), 30_000);
        assert_eq!(full_play_threshold_ms(-5.0, SHORT_TRACK_MIN_MS), 30_000);
        assert_eq!(full_play_threshold_ms(60.0, SHORT_TRACK_MIN_MS), 30_000);
        assert_eq!(full_play_threshold_ms(180.0, SHORT_TRACK_MIN_MS), 30_000);
        assert_eq!(full_play_threshold_ms(40.0, SHORT_TRACK_MIN_MS), 20_000);
        assert_eq!(full_play_threshold_ms(10.0, SHORT_TRACK_MIN_MS), 5_000);
        assert_eq!(full_play_threshold_ms(6.0, SHORT_TRACK_MIN_MS), 5_000);
    }
}
