use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_api::Hosts;
use sc_app::Change;
use sc_auth::AuthChange;
use sc_settings::LyricsHighlight;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep_until};

use crate::active::{earliest, locate, sung};
use crate::lyrics::{Demand, Inner, Lyrics};
use crate::view::LyricsActive;

const SLACK: Duration = Duration::from_millis(2);
const LONGEST: f64 = 3600.0;
const CLOCK_KEY: &str = "player.clock";
const NOW_KEY: &str = "player.now";

pub(crate) async fn run(
    weak: Weak<Inner>,
    wake: Arc<Notify>,
    mut bus: Receiver<Change>,
    mut auth: Receiver<AuthChange>,
    mut hosts: watch::Receiver<Hosts>,
) {
    let mut reachable = hosts.borrow().reachable;
    let (mut known, mut deadline) = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let lyrics = Lyrics(inner);
        let known = lyrics.user();
        lyrics.flush_soon();
        let out = lyrics.tick();
        drop(lyrics);
        out.publish();
        (known, out.deadline)
    };
    loop {
        let timer = async {
            match deadline {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        enum Step {
            Slice(Arc<str>),
            StaleComments,
            Flush,
            HostChanged,
            Tick,
        }
        let step = tokio::select! {
            change = bus.recv() => match change {
                Ok(Change::Slice(slice)) => Step::Slice(slice.key),
                Ok(Change::Event(_)) => continue,
                Err(RecvError::Lagged(_)) => Step::StaleComments,
                Err(RecvError::Closed) => return,
            },
            change = auth.recv() => match change {
                Ok(AuthChange::SignedIn | AuthChange::Recovered) | Err(RecvError::Lagged(_)) => Step::Flush,
                Ok(_) => Step::Tick,
                Err(RecvError::Closed) => return,
            },
            changed = hosts.changed() => {
                if changed.is_err() {
                    return;
                }
                Step::HostChanged
            }
            () = wake.notified() => Step::Tick,
            () = timer => Step::Tick,
        };
        let out = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let lyrics = Lyrics(inner);
            match step {
                Step::Slice(key) => {
                    if &*key == sc_auth::SLICE_KEY {
                        let user = lyrics.user();
                        if user.is_some() && user != known {
                            lyrics.flush_soon();
                        }
                        known = user;
                    }
                    let own = matches!(&*key, CLOCK_KEY | NOW_KEY | sc_settings::SLICE_KEY);
                    if !own && !lyrics.mark_comments(&key) {
                        continue;
                    }
                }
                Step::StaleComments => lyrics.stale_comments(),
                Step::Flush => lyrics.flush_soon(),
                Step::HostChanged => {
                    let now = hosts.borrow_and_update().reachable;
                    if now && !reachable {
                        lyrics.flush_soon();
                    }
                    reachable = now;
                }
                Step::Tick => {}
            }
            lyrics.tick()
        };
        out.publish();
        deadline = out.deadline;
    }
}

pub(crate) struct TickOutput {
    pub(crate) deadline: Option<Instant>,
    active: sc_app::Slice<LyricsActive>,
    view: LyricsActive,
    discord: watch::Sender<Option<String>>,
    shown: Option<String>,
}

impl TickOutput {
    pub(crate) fn publish(&self) {
        if self.active.read(|known| *known != self.view) {
            self.active.set(self.view.clone());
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
    pub(crate) fn tick(&self) -> TickOutput {
        let now = self.0.player.now();
        let pos = self.0.player.position();
        let (words, floating) = self.0.settings.read(|settings| {
            (
                settings.lyrics_highlight == LyricsHighlight::Word,
                settings.floating_comments,
            )
        });
        let moving = self.moving();
        let playing = now.track.as_deref();
        let mut state = self.state();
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
        self.sync_comments(&mut state, playing);
        let offset = playing.map_or(0.0, |urn| self.offset(urn));
        let mut view = LyricsActive {
            track: playing.map(str::to_owned),
            ..LyricsActive::default()
        };
        let mut next = None;
        let mut line = None;
        let crate::lyrics::State { slots, rev, .. } = &mut *state;
        if let Some(slot) = playing.and_then(|urn| slots.get_mut(urn)) {
            slot.refresh(offset, rev);
            if let Some(display) = slot
                .display
                .as_ref()
                .filter(|display| !display.lines.is_empty())
            {
                let here = locate(display, pos, words);
                view.rev = slot.rev;
                view.line = here.line;
                view.speech = here.speech;
                view.word = here.word;
                next = here.next;
                line = sung(display, here.line, pos);
            }
        }
        let comment = self.locate_comments(&mut state, pos, floating);
        let discord = state.discord;
        drop(state);
        let boundary = comment.map_or(next, |time| earliest(next, time));
        let deadline = boundary.filter(|_| moving).map(|boundary| {
            let wait = ((boundary - pos) / now.rate.max(0.05)).clamp(0.0, LONGEST);
            Instant::now() + Duration::from_secs_f64(wait) + SLACK
        });
        let shown = if discord && now.playing { line } else { None };
        TickOutput {
            deadline,
            active: self.0.active.clone(),
            view,
            discord: self.0.discord.clone(),
            shown,
        }
    }

    fn moving(&self) -> bool {
        self.0
            .store
            .get(CLOCK_KEY)
            .is_some_and(|clock| clock.value["playing"] == true)
    }

    pub fn set_discord(&self, on: bool) {
        self.state().discord = on;
        self.ensure_playing(on);
        self.wake();
    }

    pub fn discord_line(&self) -> tokio::sync::watch::Receiver<Option<String>> {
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
