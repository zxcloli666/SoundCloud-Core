use std::time::Duration;

use sc_settings::LyricsHighlight;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::active::{earliest, locate, sung};
use crate::lyrics::{Demand, Lyrics};
use crate::view::LyricsActive;

const SLACK: Duration = Duration::from_millis(2);
const LONGEST: f64 = 3600.0;

pub(crate) struct TickOutput {
    pub(crate) deadline: Option<Instant>,
    publish_active: bool,
    active: sc_app::Slice<LyricsActive>,
    view: LyricsActive,
    discord: watch::Sender<Option<String>>,
    shown: Option<String>,
}

impl TickOutput {
    pub(crate) fn publish(&self) {
        if self.publish_active {
            self.active.set_if_changed(self.view.clone());
        }
        self.discord.send_if_modified(|current| {
            let differs = *current != self.shown;
            if differs {
                *current = self.shown.clone();
            }
            differs
        });
    }
}

impl Lyrics {
    pub(crate) fn discord_enabled(&self) -> bool {
        self.state().discord
    }

    pub(crate) fn on_hide(&self) {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        let mut stale = Vec::new();
        for (urn, slot) in &state.slots {
            let active =
                slot.task.is_some() || (!slot.align_requesting && slot.align_task.is_some());
            if active && self.demand(&state, urn, playing.as_deref()) == Demand::No {
                stale.push(urn.clone());
            }
        }
        for urn in stale {
            if let Some(slot) = state.slots.get_mut(&urn) {
                if let Some(task) = slot.task.take() {
                    task.abort();
                }
                if !slot.align_requesting
                    && let Some(task) = slot.align_task.take()
                {
                    task.abort();
                }
                slot.fetching = false;
                slot.polling = false;
            }
        }
    }

    pub(crate) fn on_show(&self) {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        let watched: Vec<String> = state.watch.keys().cloned().collect();
        for urn in watched {
            self.ensure_in(&mut state, &urn, playing.as_deref());
        }
        if let Some(urn) = playing.as_deref()
            && self.demand(&state, urn, Some(urn)) != Demand::No
        {
            self.ensure_in(&mut state, urn, Some(urn));
        }
        if state.comments.on {
            state.comments.dirty = true;
        }
    }

    pub(crate) fn tick(&self) -> TickOutput {
        let drawing = *self.0.drawing.borrow();
        let now = self.0.player.now();
        let clock = self.0.player.clock();
        let pos = self.0.player.position();
        let moving = clock.playing;
        let playing = now.track.as_deref();
        let mut state = self.state();
        let discord = state.discord;
        if !drawing && !discord {
            return TickOutput {
                deadline: None,
                publish_active: false,
                active: self.0.active.clone(),
                view: LyricsActive::default(),
                discord: self.0.discord.clone(),
                shown: None,
            };
        }
        let (words, floating) = if drawing {
            self.0.settings.read(|settings| {
                (
                    settings.lyrics_highlight == LyricsHighlight::Word,
                    settings.floating_comments,
                )
            })
        } else {
            (false, false)
        };
        let changed = state.playing.as_deref() != playing;
        if changed {
            state.playing = playing.map(str::to_owned);
        }
        if let Some(urn) = playing
            && (changed || !state.slots.contains_key(urn))
            && self.demand(&state, urn, playing) != Demand::No
        {
            self.ensure_in(&mut state, urn, playing);
        }
        if drawing {
            self.sync_comments(&mut state, playing);
        }
        let offset = playing.map_or(0.0, |urn| self.offset(urn));
        let mut view = LyricsActive {
            track: playing.map(str::to_owned),
            ..LyricsActive::default()
        };
        let mut next = None;
        let mut line = None;
        let demand = playing.map_or(Demand::No, |urn| self.demand(&state, urn, playing));
        let crate::lyrics::State { slots, rev, .. } = &mut *state;
        if demand != Demand::No
            && let Some(slot) = playing.and_then(|urn| slots.get_mut(urn))
        {
            slot.refresh(offset, rev);
            if let Some(display) = slot
                .display
                .as_ref()
                .filter(|display| !display.lines.is_empty())
            {
                let here = locate(display, pos, words);
                if demand == Demand::Full {
                    view.rev = slot.rev;
                    view.line = here.line;
                    view.speech = here.speech;
                    view.word = here.word;
                }
                next = here.next;
                line = sung(display, here.line, pos);
            }
        }
        let comment = if drawing {
            self.locate_comments(&mut state, pos, floating)
        } else {
            None
        };
        drop(state);
        let boundary = comment.map_or(next, |time| earliest(next, time));
        let deadline = boundary.filter(|_| moving).map(|boundary| {
            let wait = ((boundary - pos) / clock.rate.max(0.05)).clamp(0.0, LONGEST);
            Instant::now() + Duration::from_secs_f64(wait) + SLACK
        });
        let shown = if discord && now.playing { line } else { None };
        TickOutput {
            deadline,
            publish_active: drawing,
            active: self.0.active.clone(),
            view,
            discord: self.0.discord.clone(),
            shown,
        }
    }

    pub fn set_discord(&self, on: bool) {
        self.state().discord = on;
        self.ensure_playing(on);
        self.wake();
    }

    pub fn discord_line(&self) -> watch::Receiver<Option<String>> {
        self.0.discord.subscribe()
    }

    pub(crate) fn ensure_playing(&self, wanted: bool) {
        if !wanted {
            return;
        }
        if let Some(urn) = self.0.player.now().track {
            self.ensure(&urn);
        }
    }
}
