use sc_api::Call;
use sc_player::{TasteKind, TasteNote};
use serde_json::json;

use crate::keys::ListKey;
use crate::library::Library;

pub const MOMENT_WINDOW_MS: u64 = 30_000;
const INTRO_SHARE: f64 = 0.08;
const FALLBACK_SHARE: f64 = 0.35;
const MIN_SCAN_MS: u64 = 20_000;
const LATE_SKIP_SHARE: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MomentWindow {
    pub start_ms: u64,
    pub length_ms: u64,
}

pub fn moment_window(
    duration_ms: u64,
    highlight: Option<(u64, u64)>,
    samples: Option<&[f32]>,
) -> MomentWindow {
    if let Some((start_ms, length_ms)) = highlight
        && length_ms > 0
    {
        return fit_window(duration_ms, start_ms, length_ms);
    }
    let scan_ms = MOMENT_WINDOW_MS.max(MIN_SCAN_MS);
    let guess = match samples {
        Some(values) if !values.is_empty() => loudest_start_ms(values, duration_ms, scan_ms),
        _ => (duration_ms as f64 * FALLBACK_SHARE).round() as u64,
    };
    fit_window(duration_ms, guess, MOMENT_WINDOW_MS)
}

fn fit_window(duration_ms: u64, start_ms: u64, length_ms: u64) -> MomentWindow {
    let length = if duration_ms > 0 {
        length_ms.min(duration_ms)
    } else {
        length_ms
    };
    let latest = duration_ms.saturating_sub(length);
    MomentWindow {
        start_ms: start_ms.min(latest),
        length_ms: length,
    }
}

fn loudest_start_ms(values: &[f32], duration_ms: u64, window_ms: u64) -> u64 {
    let n = values.len();
    let fallback = (duration_ms as f64 * FALLBACK_SHARE).round() as u64;
    if n == 0 || duration_ms <= window_ms {
        return fallback;
    }
    let width = ((n as f64 * window_ms as f64) / duration_ms as f64)
        .round()
        .max(1.0) as usize;
    let from = ((n as f64) * INTRO_SHARE).floor() as usize;
    if from + width >= n {
        return fallback;
    }
    let mut sum: f64 = values[from..from + width]
        .iter()
        .map(|&v| f64::from(v))
        .sum();
    let mut best = sum;
    let mut best_at = from;
    for i in (from + 1)..=(n - width) {
        sum += f64::from(values[i + width - 1]) - f64::from(values[i - 1]);
        if sum > best {
            best = sum;
            best_at = i;
        }
    }
    ((best_at as f64 / n as f64) * duration_ms as f64).round() as u64
}

impl Library {
    pub fn moment_leave(&self, urn: &str, share: f64, finished: bool) {
        let clamped = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let completed = finished || clamped >= LATE_SKIP_SHARE;
        if completed {
            let note = TasteNote {
                kind: TasteKind::FullPlay,
                urn: urn.to_owned(),
                share: Some(1.0),
            };
            self.0.player.note_taste(note);
        } else if clamped > 0.0 {
            let note = TasteNote {
                kind: TasteKind::Skip,
                urn: urn.to_owned(),
                share: Some(clamped),
            };
            self.0.player.note_taste(note);
            if let Some(user_urn) = self.me() {
                let body = json!({
                    "scUserId": user_urn,
                    "scTrackId": urn,
                    "eventType": "skip",
                    "positionPct": clamped,
                });
                self.0
                    .player
                    .send_taste(Call::post("/events").json(&body).quiet());
            }
        }
        self.flush_moments_feedback();
    }

    pub fn moment_listen_full(&self, urn: &str, start_ms: u64) -> bool {
        let Some(track) = self.0.entities.track(urn).filter(|t| !t.is_locked()) else {
            return false;
        };
        self.0.player.note_taste(TasteNote {
            kind: TasteKind::Superlike,
            urn: urn.to_owned(),
            share: None,
        });
        self.flush_moments_feedback();
        self.0.player.play_at(track, start_ms as f64 / 1000.0);
        true
    }

    fn flush_moments_feedback(&self) {
        self.flush_session_feedback(|key| matches!(key, ListKey::Moments { .. }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_window_is_clamped_to_duration() {
        let win = moment_window(120_000, Some((105_000, 30_000)), None);
        assert_eq!(
            win,
            MomentWindow {
                start_ms: 90_000,
                length_ms: 30_000,
            }
        );
    }

    #[test]
    fn loudest_scan_skips_intro_and_finds_peak() {
        let mut samples = vec![0.1f32; 100];
        for s in &mut samples[0..8] {
            *s = 1.0;
        }
        for s in &mut samples[50..70] {
            *s = 0.9;
        }
        let win = moment_window(200_000, None, Some(&samples));
        assert!(win.start_ms >= 80_000 && win.start_ms <= 120_000);
        assert_eq!(win.length_ms, MOMENT_WINDOW_MS);
    }

    #[test]
    fn short_track_uses_full_duration() {
        let win = moment_window(18_000, None, None);
        assert_eq!(
            win,
            MomentWindow {
                start_ms: 0,
                length_ms: 18_000,
            }
        );
    }

    #[test]
    fn fallback_uses_35_percent_when_no_highlight_or_waveform() {
        let win = moment_window(200_000, None, None);
        assert_eq!(
            win,
            MomentWindow {
                start_ms: 70_000,
                length_ms: 30_000,
            }
        );
    }
}
