use tokio::time::Instant;

use crate::state::{State, read_moment_feed};
use crate::sync::{
    DRIFT_HOLD_SEC, SyncDecision, phase_of, safe_rate, signed_drift, sync_step, valid_duration,
    video_target,
};
use crate::types::{VideoHost, VideoReportArgs, VideoSyncPhase};
use crate::video::Video;

impl Video {
    pub fn report(&self, args: VideoReportArgs) {
        if !args.position_s.is_finite() {
            return;
        }
        let now = Instant::now();
        let effects = {
            let mut state = self.state();
            let settings = self.0.settings.get();
            let still = !settings.video_user_set && state.reduced_motion;
            let mut force_seek = false;
            {
                let State {
                    clock,
                    audio,
                    visible,
                    last_host,
                    curtain,
                    active,
                    anchor,
                    ..
                } = &mut *state;
                let now_ms = clock.now_ms(now);
                let is_moments = *last_host == VideoHost::Moments;
                let (audio_s, base_rate) = if is_moments {
                    let main = self.0.player.current();
                    let pos = read_moment_feed(&self.0.store, main.as_ref(), now_ms)
                        .map_or(0.0, |m| m.audio_s);
                    (pos, 1.0)
                } else {
                    (audio.position(now), safe_rate(audio.rate))
                };
                let want_play = anchor.playing;
                let Some(active) = active.as_mut() else {
                    return;
                };
                if active.track != args.track || active.src.is_none() {
                    return;
                }
                if let Some(dur) = valid_duration(args.duration_s) {
                    let had_dur = active.duration_s;
                    active.duration_s = Some(dur);
                    if active.picked.r#loop && had_dur.is_none() && anchor.position_s >= dur {
                        force_seek = true;
                    }
                }
                let looped = active.picked.r#loop;
                let offset_ms = active.picked.offset_ms;
                let duration_s = active.duration_s;
                let nudging = active.nudging;

                if !still && *visible && anchor.playing && !force_seek {
                    match sync_step(
                        audio_s,
                        args.position_s,
                        offset_ms,
                        looped,
                        duration_s,
                        base_rate,
                        nudging,
                    ) {
                        SyncDecision::Wait | SyncDecision::End(_) => {
                            active.nudging = false;
                        }
                        SyncDecision::Hold { rate } => {
                            active.nudging = false;
                            if (anchor.rate - rate).abs() > 1e-6 {
                                let target = video_target(audio_s, offset_ms, looped, duration_s);
                                let (phase, pos) = phase_of(target);
                                anchor.position_s = pos;
                                anchor.at_ms = now_ms;
                                anchor.rate = rate;
                                anchor.phase = phase;
                            }
                        }
                        SyncDecision::Nudge { rate } => {
                            active.nudging = true;
                            if (anchor.rate - rate).abs() > 1e-6 {
                                anchor.position_s = args.position_s;
                                anchor.at_ms = now_ms;
                                anchor.rate = rate;
                            }
                        }
                        SyncDecision::Jump { position_s, rate } => {
                            active.nudging = false;
                            anchor.seek_epoch += 1;
                            anchor.position_s = position_s;
                            anchor.at_ms = now_ms;
                            anchor.rate = rate;
                        }
                    }
                } else if !still
                    && *visible
                    && !anchor.playing
                    && anchor.phase == VideoSyncPhase::Active
                    && args.ready
                    && !force_seek
                {
                    let target = video_target(audio_s, offset_ms, looped, duration_s);
                    let (_, target_pos) = phase_of(target);
                    if signed_drift(args.position_s, target_pos, looped, duration_s).abs()
                        > DRIFT_HOLD_SEC
                    {
                        force_seek = true;
                    }
                }

                curtain.on_report(
                    now,
                    args.ready,
                    args.buffering,
                    want_play,
                    self.0.timing.curtain,
                );
            }
            self.reconcile_locked(&mut state, force_seek).1
        };
        self.apply_effects(effects);
        self.wake();
    }
}
