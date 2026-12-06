use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_app::Change;
use sc_player::{DECK_KEY, NOW_KEY, PREVIEW_KEY, PlayerEvent, QUEUE_KEY};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep_until};

use crate::pick::pick_video;
use crate::state::AudioClock;
use crate::sync::{DRIFT_JUMP_SEC, safe_rate};
use crate::video::{Inner, Video};

impl Video {
    pub(crate) fn on_player_clock(&self, live: bool) {
        let clock = self.0.player.clock();
        let now = Instant::now();
        let next_pos = if live {
            self.0.player.position().max(0.0)
        } else {
            clock.pos.max(0.0)
        };
        let mut state = self.state();
        let prev = state.audio.position(now);
        if (next_pos - prev).abs() > DRIFT_JUMP_SEC {
            state.audio_jumped = true;
            state.last_jump_pos = Some((next_pos, now));
        } else {
            state.last_jump_pos = None;
        }
        state.audio = AudioClock {
            pos: next_pos,
            rate: safe_rate(clock.rate),
            playing: clock.playing,
            received_at: now,
        };
    }

    pub(crate) fn on_seek(&self, pos: f64) -> bool {
        let now = Instant::now();
        let pos = pos.max(0.0);
        let mut state = self.state();
        if state.last_jump_pos.take().is_some_and(|(prev, at)| {
            (prev - pos).abs() < 1e-3
                && now.saturating_duration_since(at) < Duration::from_millis(200)
        }) {
            return false;
        }
        state.audio.pos = pos;
        state.audio.received_at = now;
        true
    }

    pub(crate) fn on_hide(&self) {
        let _ = self.reconcile(false);
        self.warm_hidden();
    }

    pub(crate) fn warm_hidden(&self) {
        let settings = self.0.settings.get();
        if !settings.video_enabled {
            return;
        }
        let current = self.0.player.current();
        let upcoming = self.0.player.upcoming();
        let (current_url, upcoming_url) = {
            let mut state = self.state();
            if !state.h264 {
                return;
            }
            let empty = HashSet::new();
            let cur = current.as_ref().and_then(|t| {
                let failed = state.failed.get(&t.urn).unwrap_or(&empty);
                pick_video(
                    t.videos.as_deref(),
                    &settings.video_order,
                    &settings.video_off,
                    failed,
                    self.0.cache.source(),
                )
                .map(|p| p.url)
            });
            let next = upcoming.as_ref().and_then(|t| {
                if current.as_ref().is_some_and(|c| c.urn == t.urn) {
                    return None;
                }
                let failed = state.failed.get(&t.urn).unwrap_or(&empty);
                pick_video(
                    t.videos.as_deref(),
                    &settings.video_order,
                    &settings.video_off,
                    failed,
                    self.0.cache.source(),
                )
                .map(|p| p.url)
            });
            if let Some(url) = &next {
                state.prefetched_url = Some(url.clone());
            }
            (cur, next)
        };
        if let Some(url) = current_url {
            let _ = self.0.cache.load_front(&url);
        }
        if let Some(url) = upcoming_url {
            let _ = self.0.cache.load_ahead(&url);
        }
    }
}

pub(crate) async fn run(weak: Weak<Inner>, wake: Arc<Notify>, mut drawing: watch::Receiver<bool>) {
    let mut was_hidden = false;
    loop {
        if !*drawing.borrow_and_update() {
            was_hidden = true;
            let mut events = {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let video = Video(inner);
                video.warm_hidden();
                video.0.player.subscribe()
            };
            loop {
                tokio::select! {
                    biased;
                    shown = drawing.wait_for(|&shown| shown) => {
                        if shown.is_err() {
                            return;
                        }
                        break;
                    }
                    event = events.recv() => match event {
                        Ok(PlayerEvent::Track(_)) | Err(RecvError::Lagged(_)) => {
                            let Some(inner) = weak.upgrade() else {
                                return;
                            };
                            Video(inner).warm_hidden();
                        }
                        Ok(_) => {}
                        Err(RecvError::Closed) => return,
                    },
                }
            }
        }
        let (mut bus, mut events, mut clock, mut deadline) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let video = Video(inner);
            let bus = video.0.store.bus().subscribe();
            let events = video.0.player.subscribe();
            let clock = video.0.player.watch_clock();
            video.on_player_clock(was_hidden);
            was_hidden = false;
            let deadline = video.reconcile(false);
            (bus, events, clock, deadline)
        };
        loop {
            let timer = async {
                match deadline {
                    Some(at) => sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            enum Step {
                Clock,
                Reconcile,
                Seek(f64),
                Wake,
                Hidden,
            }
            let step = tokio::select! {
                change = bus.recv() => match change {
                    Ok(Change::Slice(slice)) => match &*slice.key {
                        NOW_KEY | PREVIEW_KEY | QUEUE_KEY | DECK_KEY | sc_settings::SLICE_KEY => {
                            Step::Reconcile
                        }
                        _ => continue,
                    },
                    Ok(Change::Event(_)) => continue,
                    Err(RecvError::Lagged(_)) => Step::Clock,
                    Err(RecvError::Closed) => return,
                },
                event = events.recv() => match event {
                    Ok(PlayerEvent::Seek(pos)) => Step::Seek(pos),
                    Ok(
                        PlayerEvent::Track(_)
                        | PlayerEvent::Playing(_)
                        | PlayerEvent::Speed { .. }
                        | PlayerEvent::Ended(_),
                    ) => Step::Clock,
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => Step::Clock,
                    Err(RecvError::Closed) => return,
                },
                changed = clock.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let _ = clock.borrow_and_update();
                    Step::Clock
                }
                hidden = drawing.wait_for(|&shown| !shown) => {
                    if hidden.is_err() {
                        return;
                    }
                    Step::Hidden
                }
                () = wake.notified() => Step::Wake,
                () = timer => Step::Wake,
            };
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let video = Video(inner);
            match step {
                Step::Hidden => {
                    video.on_hide();
                    break;
                }
                Step::Clock => {
                    video.on_player_clock(false);
                    deadline = video.reconcile(false);
                }
                Step::Seek(pos) => {
                    let force_seek = video.on_seek(pos);
                    deadline = video.reconcile(force_seek);
                }
                Step::Reconcile | Step::Wake => {
                    deadline = video.reconcile(false);
                }
            }
        }
    }
}
