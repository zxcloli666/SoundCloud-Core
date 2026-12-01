use std::time::Duration;

use sc_settings::VideoPlace;
use tokio::time::Instant;

use crate::types::{VideoCurtain, VideoFit, VideoHost};

#[derive(Clone, Copy, Debug)]
pub struct CurtainTiming {
    pub fade: Duration,
    pub load_mark_delay: Duration,
    pub hold_frame: Duration,
    pub end_hold: Duration,
    pub stall: Duration,
}

impl Default for CurtainTiming {
    fn default() -> Self {
        Self {
            fade: Duration::from_millis(300),
            load_mark_delay: Duration::from_millis(250),
            hold_frame: Duration::from_millis(700),
            end_hold: Duration::from_millis(1500),
            stall: Duration::from_secs(30),
        }
    }
}

#[derive(Default)]
pub struct Claims {
    entries: Vec<(String, VideoHost)>,
}

impl Claims {
    pub fn claim(&mut self, id: String, host: VideoHost) {
        if let Some(existing) = self.entries.iter_mut().find(|(known, _)| *known == id) {
            existing.1 = host;
            return;
        }
        self.entries.push((id, host));
    }

    pub fn release(&mut self, id: &str) {
        self.entries.retain(|(known, _)| known != id);
    }

    pub fn owner(&self, place: VideoPlace) -> (Option<String>, VideoHost, VideoFit) {
        let mut best: Option<&(String, VideoHost)> = None;
        for entry in &self.entries {
            if best.is_none_or(|current| entry.1.rank() >= current.1.rank()) {
                best = Some(entry);
            }
        }
        match best {
            Some((id, host)) => (Some(id.clone()), *host, host.fit()),
            None => {
                let host = VideoHost::of_place(place);
                (None, host, host.fit())
            }
        }
    }
}

#[derive(Default)]
pub struct CurtainState {
    pub ready: bool,
    shown: bool,
    opaque: bool,
    fade_ms: u32,
    opaque_at: Option<Instant>,
    loading_at: Option<Instant>,
    loading_shown: bool,
    hold_drop_at: Option<Instant>,
    stall_at: Option<Instant>,
    ended_at: Option<Instant>,
}

pub struct CurtainOut {
    pub view: VideoCurtain,
    pub stalled: bool,
    pub next: Option<Instant>,
}

impl CurtainState {
    pub fn drop_immediate(&mut self) {
        self.ready = false;
        self.shown = false;
        self.opaque = false;
        self.fade_ms = 0;
        self.opaque_at = None;
        self.hold_drop_at = None;
        self.stall_at = None;
        self.ended_at = None;
    }

    pub fn on_report(
        &mut self,
        now: Instant,
        ready: bool,
        buffering: bool,
        want_play: bool,
        timing: CurtainTiming,
    ) {
        if ready && !buffering {
            self.ready = true;
            self.hold_drop_at = None;
            self.stall_at = None;
            return;
        }
        if buffering {
            if self.ready && self.hold_drop_at.is_none() {
                self.hold_drop_at = Some(now + timing.hold_frame);
            }
            if want_play && self.stall_at.is_none() {
                self.stall_at = Some(now + timing.stall);
            }
            return;
        }
        self.ready = false;
        self.hold_drop_at = None;
        if want_play && self.stall_at.is_none() {
            self.stall_at = Some(now + timing.stall);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn evaluate(
        &mut self,
        now: Instant,
        wanted: bool,
        ended: bool,
        want_play: bool,
        active_host: VideoHost,
        cover_opacity_setting: f64,
        timing: CurtainTiming,
    ) -> CurtainOut {
        if self.hold_drop_at.is_some_and(|at| now >= at) {
            self.ready = false;
            self.hold_drop_at = None;
        }

        let (effective_wanted, end_deadline) = if ended {
            let since = *self.ended_at.get_or_insert(now);
            let until = since + timing.end_hold;
            let hold = wanted && self.ready && now < until;
            (hold, hold.then_some(until))
        } else {
            self.ended_at = None;
            (wanted, None)
        };

        let mut stalled = false;
        if effective_wanted && want_play && !self.ready {
            self.stall_at.get_or_insert(now + timing.stall);
        } else if !want_play || (self.ready && self.hold_drop_at.is_none()) {
            self.stall_at = None;
        }
        if want_play && self.stall_at.is_some_and(|at| now >= at) {
            self.stall_at = None;
            stalled = true;
        }

        let want_show = effective_wanted && self.ready;
        if want_show != self.shown {
            self.shown = want_show;
            self.fade_ms = timing.fade.as_millis() as u32;
            if want_show {
                self.opaque_at = Some(now + timing.fade);
            } else {
                self.opaque = false;
                self.opaque_at = None;
            }
        }
        if self.shown && self.opaque_at.is_some_and(|at| now >= at) {
            self.opaque = true;
            self.opaque_at = None;
        }

        if effective_wanted && !self.ready {
            if !self.loading_shown {
                let at = *self.loading_at.get_or_insert(now + timing.load_mark_delay);
                if now >= at {
                    self.loading_shown = true;
                    self.loading_at = None;
                }
            }
        } else {
            self.loading_shown = false;
            self.loading_at = None;
        }

        let cover_opacity = if self.opaque && active_host == VideoHost::PlayerBackground {
            cover_opacity_setting
        } else {
            1.0
        };
        let next = [
            self.opaque_at,
            self.loading_at,
            self.hold_drop_at,
            self.stall_at,
            end_deadline,
        ]
        .into_iter()
        .flatten()
        .min();

        CurtainOut {
            view: VideoCurtain {
                shown: self.shown,
                opaque: self.opaque,
                fade_ms: self.fade_ms,
                cover_opacity,
                loading: self.loading_shown,
            },
            stalled,
            next,
        }
    }
}
