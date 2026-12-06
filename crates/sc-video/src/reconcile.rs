use std::collections::HashSet;
use std::time::Duration;

use sc_app::Store as AppStore;
use sc_player::DECK_KEY;
use tokio::time::Instant;

use crate::anchor::{LONGEST_WAIT_SECS, SLACK, check_prefetch, update_anchor};
use crate::effects::SideEffects;
use crate::pick::pick_video;
use crate::source::route_url;
use crate::state::{ActiveVideo, State, read_moment_feed, record_failure};
use crate::sync::safe_rate;
use crate::types::{VideoHost, VideoNow, VideoStatus, VideoSyncPhase};
use crate::video::Video;

impl Video {
    pub(crate) fn reconcile(&self, force_seek: bool) -> Option<Instant> {
        let (deadline, effects) = {
            let mut state = self.state();
            self.reconcile_locked(&mut state, force_seek)
        };
        self.apply_effects(effects);
        deadline
    }

    pub(crate) fn reconcile_locked(
        &self,
        state: &mut State,
        mut force_seek: bool,
    ) -> (Option<Instant>, SideEffects) {
        let mut effects = SideEffects::default();
        if !*self.0.drawing.borrow() {
            state.visible = false;
            if state.anchor.playing {
                state.anchor.playing = false;
                self.publish_sync(state.anchor.clone());
            }
            return (None, effects);
        }
        for _ in 0..4 {
            let now = Instant::now();
            let settings = self.0.settings.get();
            let main_track = self.0.player.current();
            let player_now = self.0.player.now();
            let visible = *self.0.drawing.borrow();
            let deck_duration = read_deck_duration(&self.0.store);
            let upcoming = self.0.player.upcoming();
            let now_ms = state.clock.now_ms(now);

            let (owner, host, fit) = state.claims.owner(settings.video_place);
            let is_moments = host == VideoHost::Moments;
            let moment_feed = if is_moments {
                read_moment_feed(&self.0.store, main_track.as_ref(), now_ms)
            } else {
                None
            };
            let track = if is_moments {
                moment_feed.as_ref().map(|m| m.track.clone())
            } else {
                main_track
            };
            let play_seq = if is_moments { 0 } else { player_now.play_seq };
            let base_rate = if is_moments {
                1.0
            } else {
                safe_rate(player_now.rate)
            };
            let audio_s = if is_moments {
                moment_feed.as_ref().map_or(0.0, |m| m.audio_s)
            } else {
                state.audio.position(now)
            };
            let audio_playing = if is_moments {
                moment_feed.as_ref().is_some_and(|m| m.playing)
            } else {
                state.audio.playing && player_now.playing
            };

            if settings.video_enabled
                && !state.was_enabled
                && let Some(track) = &track
            {
                state.failed.remove(&track.urn);
            }
            state.was_enabled = settings.video_enabled;
            if settings.video_cache_limit_mb != state.last_limit_mb {
                state.last_limit_mb = settings.video_cache_limit_mb;
                effects.trim_needed = true;
            }

            let became_visible = visible && !state.visible;
            state.visible = visible;

            let allowed = settings.video_enabled && state.h264;
            let empty_fails = HashSet::new();
            let picked = if allowed {
                track.as_ref().and_then(|t| {
                    let failed = state.failed.get(&t.urn).unwrap_or(&empty_fails);
                    pick_video(
                        t.videos.as_deref(),
                        &settings.video_order,
                        &settings.video_off,
                        failed,
                        self.0.cache.source(),
                    )
                })
            } else {
                None
            };

            let mut new_active = false;
            match (track.as_ref(), picked) {
                (Some(track), Some(picked)) => {
                    let same = state.active.as_ref().is_some_and(|active| {
                        active.track == track.urn
                            && active.play_seq == play_seq
                            && active.picked == picked
                    });
                    if !same {
                        state.open_seq += 1;
                        let seq = state.open_seq;
                        state.curtain.drop_immediate();
                        let src = if let Some(name) = self.0.cache.cached_name(&picked.url) {
                            effects.touch_name = Some(name.clone());
                            Some(route_url(&name))
                        } else if let Err(err) = self.0.cache.source().check(&picked.url) {
                            tracing::warn!(urn = %track.urn, error = %err, "[Video] source refused");
                            record_failure(&mut state.failed, &track.urn, picked.kind);
                            state.active = None;
                            force_seek = true;
                            continue;
                        } else {
                            effects.open_job =
                                Some((seq, track.urn.clone(), picked.kind, picked.url.clone()));
                            None
                        };
                        let src_ready = src.is_some();
                        state.active = Some(ActiveVideo {
                            track: track.urn.clone(),
                            play_seq,
                            picked,
                            open_seq: seq,
                            src,
                            src_ready,
                            base_rate,
                            duration_s: None,
                            nudging: false,
                        });
                        new_active = true;
                    }
                }
                _ => {
                    if state.active.is_some() {
                        state.active = None;
                        state.curtain.drop_immediate();
                    }
                }
            }

            let host_changed = host != state.last_host;
            let owner_changed = owner != state.last_owner && state.last_owner.is_some();
            if host_changed || owner_changed {
                state.curtain.drop_immediate();
            }
            state.last_owner = owner.clone();
            state.last_host = host;

            let still = !settings.video_user_set && state.reduced_motion;

            let (wanted, boundary_wait) = update_anchor(
                state,
                still,
                audio_s,
                audio_playing,
                base_rate,
                visible,
                now_ms,
                new_active,
                force_seek,
                became_visible,
            );

            let ended = state.anchor.phase == VideoSyncPhase::Ended;
            let want_play = state.anchor.playing;
            let curtain = state.curtain.evaluate(
                now,
                wanted,
                ended,
                want_play,
                host,
                settings.video_cover_opacity,
                self.0.timing.curtain,
            );

            if curtain.stalled
                && let Some(active) = state.active.take()
            {
                tracing::warn!(urn = %active.track, kind = ?active.picked.kind, "[Video] playback stalled");
                record_failure(&mut state.failed, &active.track, active.picked.kind);
                state.curtain.drop_immediate();
                force_seek = true;
                continue;
            }

            let prefetch_deadline = if allowed && !is_moments {
                check_prefetch(
                    state,
                    track.as_deref(),
                    upcoming.as_deref(),
                    deck_duration,
                    audio_s,
                    audio_playing,
                    base_rate,
                    &settings.video_order,
                    &settings.video_off,
                    self.0.cache.source(),
                    self.0.timing.prefetch_left,
                    now,
                    &mut effects.prefetch_url,
                )
            } else {
                None
            };

            let status = if !settings.video_enabled {
                VideoStatus::Off
            } else if !state.h264 {
                VideoStatus::NoCodec
            } else if let Some(active) = &state.active {
                if active.src.is_none() || curtain.view.loading {
                    VideoStatus::Loading
                } else {
                    VideoStatus::Ready
                }
            } else if track
                .as_ref()
                .is_some_and(|t| state.failed.get(&t.urn).is_some_and(|s| !s.is_empty()))
            {
                VideoStatus::Failed
            } else {
                VideoStatus::None
            };

            let view = VideoNow {
                track: track.as_ref().map(|t| t.urn.clone()),
                status,
                kind: state.active.as_ref().map(|a| a.picked.kind),
                src: state.active.as_ref().and_then(|a| a.src.clone()),
                r#loop: state.active.as_ref().is_some_and(|a| a.picked.r#loop),
                offset_ms: state.active.as_ref().map_or(0, |a| a.picked.offset_ms),
                place: settings.video_place,
                cover_opacity: settings.video_cover_opacity,
                host,
                owner,
                fit,
                still,
                curtain: curtain.view,
                h264: state.h264,
            };

            self.publish_now(view);
            self.publish_sync(state.anchor.clone());

            let boundary_deadline = boundary_wait.map(|secs| {
                let wait = (secs / base_rate.max(0.05)).clamp(0.0, LONGEST_WAIT_SECS);
                now + Duration::from_secs_f64(wait) + SLACK
            });
            let deadline = [curtain.next, boundary_deadline, prefetch_deadline]
                .into_iter()
                .flatten()
                .min();
            return (deadline, effects);
        }
        (None, effects)
    }
}

fn read_deck_duration(store: &AppStore) -> Option<f64> {
    store.get(DECK_KEY)?.value.get("duration")?.as_f64()
}
