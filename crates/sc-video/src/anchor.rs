use std::collections::HashSet;
use std::time::Duration;

use sc_model::Track;
use sc_settings::VideoKind;
use tokio::time::Instant;

use crate::pick::pick_video;
use crate::source::SourceRule;
use crate::state::State;
use crate::sync::{next_boundary_secs, phase_of, video_target};
use crate::types::{VideoSync, VideoSyncPhase};

pub(crate) const SLACK: Duration = Duration::from_millis(2);
pub(crate) const LONGEST_WAIT_SECS: f64 = 3600.0;

#[allow(clippy::too_many_arguments)]
pub(crate) fn update_anchor(
    state: &mut State,
    still: bool,
    audio_s: f64,
    audio_playing: bool,
    base_rate: f64,
    visible: bool,
    now_ms: u64,
    new_active: bool,
    force_seek: bool,
    became_visible: bool,
) -> (bool, Option<f64>) {
    let audio_jumped = std::mem::take(&mut state.audio_jumped);
    let still_changed = still != state.was_still;
    state.was_still = still;
    let State { active, anchor, .. } = state;
    let Some(active) = active.as_mut() else {
        if anchor.track.is_some() || anchor.playing || anchor.phase != VideoSyncPhase::Idle {
            *anchor = VideoSync {
                track: None,
                position_s: 0.0,
                at_ms: now_ms,
                rate: 1.0,
                playing: false,
                seek_epoch: anchor.seek_epoch,
                phase: VideoSyncPhase::Idle,
            };
        }
        return (false, None);
    };

    let (phase, target_pos, playing, rate, wanted, boundary) = if still {
        (VideoSyncPhase::Active, 0.0, false, 1.0, true, None)
    } else {
        let target = video_target(
            audio_s,
            active.picked.offset_ms,
            active.picked.r#loop,
            active.duration_s,
        );
        let (phase, target_pos) = phase_of(target);
        let playing =
            audio_playing && visible && phase == VideoSyncPhase::Active && active.src.is_some();
        let wanted = phase != VideoSyncPhase::Waiting;
        let boundary = if audio_playing {
            next_boundary_secs(
                audio_s,
                active.picked.offset_ms,
                active.picked.r#loop,
                active.duration_s,
            )
        } else {
            None
        };
        (phase, target_pos, playing, base_rate, wanted, boundary)
    };

    let src_became_ready = active.src.is_some() && !active.src_ready;
    if src_became_ready {
        active.src_ready = true;
    }
    let was_phase = anchor.phase;
    let was_playing = anchor.playing;
    let phase_started = was_phase == VideoSyncPhase::Waiting && phase == VideoSyncPhase::Active;
    let base_rate_changed = (active.base_rate - rate).abs() > 1e-6;
    let seek_needed = new_active
        || force_seek
        || audio_jumped
        || became_visible
        || phase_started
        || src_became_ready
        || still_changed
        || anchor.track.as_deref() != Some(active.track.as_str());

    if seek_needed {
        active.nudging = false;
        active.base_rate = rate;
        anchor.seek_epoch += 1;
        anchor.track = Some(active.track.clone());
        anchor.position_s = target_pos;
        anchor.at_ms = now_ms;
        anchor.rate = rate;
        anchor.playing = playing;
        anchor.phase = phase;
    } else if was_playing != playing
        || was_phase != phase
        || base_rate_changed
        || (!active.nudging && (anchor.rate - rate).abs() > 1e-6)
    {
        active.nudging = false;
        active.base_rate = rate;
        anchor.track = Some(active.track.clone());
        anchor.position_s = target_pos;
        anchor.at_ms = now_ms;
        anchor.rate = rate;
        anchor.playing = playing;
        anchor.phase = phase;
    }

    (wanted, boundary)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_prefetch(
    state: &mut State,
    current: Option<&Track>,
    upcoming: Option<&Track>,
    deck_duration: Option<f64>,
    audio_s: f64,
    audio_playing: bool,
    rate: f64,
    order: &[VideoKind],
    off: &[VideoKind],
    source: &SourceRule,
    prefetch_left: Duration,
    now: Instant,
    out_url: &mut Option<String>,
) -> Option<Instant> {
    let (current, upcoming) = (current?, upcoming?);
    if current.urn == upcoming.urn {
        return None;
    }
    let duration_s = deck_duration
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or_else(|| f64::from(current.duration) / 1000.0);
    if duration_s <= 0.0 {
        return None;
    }
    let remaining = (duration_s - audio_s).max(0.0);
    let left_s = prefetch_left.as_secs_f64();
    if remaining <= left_s {
        let empty = HashSet::new();
        let failed = state.failed.get(&upcoming.urn).unwrap_or(&empty);
        if let Some(picked) = pick_video(upcoming.videos.as_deref(), order, off, failed, source)
            && state.prefetched_url.as_deref() != Some(picked.url.as_str())
        {
            state.prefetched_url = Some(picked.url.clone());
            *out_url = Some(picked.url);
        }
        return None;
    }
    if !audio_playing {
        return None;
    }
    let wait = ((remaining - left_s) / rate.max(0.05)).clamp(0.0, LONGEST_WAIT_SECS);
    Some(now + Duration::from_secs_f64(wait) + SLACK)
}
