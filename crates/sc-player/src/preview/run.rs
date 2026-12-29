use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_audio::PreviewEvent;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::sleep;

use super::play::factor;
use super::types::{PlayerPreviewEnded, PlayerPreviewKind, PlayerPreviewPhase, PlayerPreviewStop};
use super::{Channel, SETTLE_MS, Shared};
use crate::deck::gain;
use crate::event::PlayerEvent;

const HANDOFF_FADE_MS: u64 = 400;

pub(super) struct Inbox {
    pub player: broadcast::Receiver<PlayerEvent>,
    pub preview: broadcast::Receiver<PreviewEvent>,
}

pub(super) async fn run(weak: Weak<Shared>, mut inbox: Inbox) {
    loop {
        tokio::select! {
            event = inbox.player.recv() => match event {
                Ok(event) => {
                    let Some(channel) = weak.upgrade().map(Channel) else {
                        return;
                    };
                    channel.on_player(event);
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            event = inbox.preview.recv() => match event {
                Ok(PreviewEvent::Ended { generation }) => {
                    let Some(channel) = weak.upgrade().map(Channel) else {
                        return;
                    };
                    channel.on_ended(generation);
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
        }
    }
}

impl Channel {
    pub(super) fn stop(&self, args: PlayerPreviewStop) {
        let mut state = self.state();
        if let Some(kind) = args.kind {
            let owns_live = state.owner == Some(kind);
            let owns_pending = matches!(state.pending, Some((_, pending)) if pending == kind);
            if !owns_live && !owns_pending {
                return;
            }
            if !owns_pending && state.pending.is_some() {
                let active = state.live.take();
                state.owner = None;
                if let Some(live) = active {
                    self.0.engine.preview().stop(args.fade_ms, live.epoch);
                }
                self.show_idle();
                return;
            }
        }
        state.epoch += 1;
        let epoch = state.epoch;
        state.pending = None;
        state.live = None;
        let owner = state.owner.take();
        let moment_pause = match owner {
            Some(PlayerPreviewKind::Hover) => None,
            _ => state.paused_main.take(),
        };
        self.0.engine.preview().stop(args.fade_ms, 0);
        self.show_idle();
        drop(state);
        match moment_pause {
            Some((urn, _)) => self.resume_main(&urn),
            None => self.settle_main(epoch),
        }
    }

    pub(super) fn pause(&self, paused: bool) {
        let state = self.state();
        let Some(live) = state.live.as_ref() else {
            return;
        };
        self.0.engine.preview().pause(paused, live.epoch);
        let phase = match paused {
            true => PlayerPreviewPhase::Paused,
            false => PlayerPreviewPhase::Playing,
        };
        self.show_live(live, phase, self.position());
    }

    pub(super) fn set_volume(&self, volume: f64) {
        let mut state = self.state();
        if state.live.is_some() {
            state.pinned_volume = true;
            self.0.engine.preview().set_volume(volume);
        }
    }

    pub(super) fn settle_main(&self, epoch: u64) {
        if self.state().paused_main.is_none() {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            sleep(Duration::from_millis(SETTLE_MS)).await;
            let Some(channel) = weak.upgrade().map(Channel) else {
                return;
            };
            let mut state = channel.state();
            if state.epoch != epoch || state.live.is_some() || state.pending.is_some() {
                return;
            }
            let Some((urn, _)) = state.paused_main.take() else {
                return;
            };
            drop(state);
            channel.resume_main(&urn);
        });
    }

    fn resume_main(&self, urn: &str) {
        let player = &self.0.player;
        let now = player.now();
        if now.track.as_deref() == Some(urn) && !now.playing {
            player.resume();
        }
    }

    fn on_player(&self, event: PlayerEvent) {
        match event {
            PlayerEvent::Volume(volume) => self.follow_volume(volume),
            PlayerEvent::Track(_) => self.hand_off(),
            PlayerEvent::Playing(true) => self.main_started(),
            _ => {}
        }
    }

    fn follow_volume(&self, volume: u32) {
        let state = self.state();
        let Some(live) = state.live.as_ref().filter(|_| !state.pinned_volume) else {
            return;
        };
        self.0
            .engine
            .preview()
            .set_volume(gain(volume) * factor(live.kind));
    }

    fn hand_off(&self) {
        let mut state = self.state();
        state.paused_main = None;
        if state.live.is_none() && state.pending.is_none() {
            return;
        }
        state.epoch += 1;
        state.pending = None;
        state.live = None;
        state.owner = None;
        self.0.engine.preview().stop(HANDOFF_FADE_MS, 0);
        self.show_idle();
    }

    fn main_started(&self) {
        let mut state = self.state();
        if !self.0.player.now().playing {
            return;
        }
        state.paused_main = None;
        if let Some((epoch, _)) = state.pending.take() {
            state.epoch += 1;
            self.0.engine.preview().stop(0, epoch);
        }
        let Some(live) = state.live.as_ref() else {
            return;
        };
        match live.kind {
            PlayerPreviewKind::Moment => {
                self.0.engine.preview().pause(true, live.epoch);
                self.show_live(live, PlayerPreviewPhase::Paused, self.position());
            }
            PlayerPreviewKind::Hover => {
                let generation = live.epoch;
                state.epoch += 1;
                state.live = None;
                state.owner = None;
                self.0.engine.preview().stop(0, generation);
                self.show_idle();
            }
        }
    }

    fn on_ended(&self, generation: u64) {
        let mut state = self.state();
        if state
            .live
            .as_ref()
            .is_none_or(|live| live.epoch != generation)
        {
            return;
        }
        let Some(live) = state.live.take() else {
            return;
        };
        if live.kind == PlayerPreviewKind::Hover {
            state.owner = None;
        }
        if state.pending.is_none() {
            state.epoch += 1;
        }
        let epoch = state.epoch;
        self.show_idle();
        drop(state);
        self.0.ended.emit(&PlayerPreviewEnded {
            urn: live.urn,
            kind: live.kind,
        });
        if live.kind == PlayerPreviewKind::Hover {
            self.settle_main(epoch);
        }
    }
}
