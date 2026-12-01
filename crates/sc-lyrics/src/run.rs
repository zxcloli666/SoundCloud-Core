use std::time::Duration;

use sc_app::Change;
use sc_auth::AuthChange;
use sc_settings::LyricsHighlight;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::{Instant, sleep_until};

use crate::active::{earliest, locate, sung};
use crate::lyrics::{Demand, Lyrics};
use crate::view::LyricsActive;

const SLACK: Duration = Duration::from_millis(2);
const LONGEST: f64 = 3600.0;
const CLOCK_KEY: &str = "player.clock";
const NOW_KEY: &str = "player.now";

pub(crate) async fn run(lyrics: Lyrics, mut bus: Receiver<Change>) {
    let mut auth = lyrics.0.auth.subscribe();
    let mut hosts = lyrics.0.api.hosts();
    let mut reachable = hosts.borrow().reachable;
    let mut known = lyrics.user();
    lyrics.flush_soon();
    let mut deadline = lyrics.tick();
    loop {
        let timer = async {
            match deadline {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            change = bus.recv() => match change {
                Ok(Change::Slice(slice)) => {
                    if &*slice.key == sc_auth::SLICE_KEY {
                        let user = lyrics.user();
                        if user.is_some() && user != known {
                            lyrics.flush_soon();
                        }
                        known = user;
                    }
                    let own = matches!(
                        &*slice.key,
                        CLOCK_KEY | NOW_KEY | sc_settings::SLICE_KEY
                    );
                    if !own && !lyrics.mark_comments(&slice.key) {
                        continue;
                    }
                }
                Ok(Change::Event(_)) => continue,
                Err(RecvError::Lagged(_)) => lyrics.stale_comments(),
                Err(RecvError::Closed) => return,
            },
            change = auth.recv() => match change {
                Ok(AuthChange::SignedIn | AuthChange::Recovered) | Err(RecvError::Lagged(_)) => {
                    lyrics.flush_soon();
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            },
            changed = hosts.changed() => {
                if changed.is_err() {
                    return;
                }
                let now = hosts.borrow_and_update().reachable;
                if now && !reachable {
                    lyrics.flush_soon();
                }
                reachable = now;
            }
            () = lyrics.0.wake.notified() => {}
            () = timer => {}
        }
        deadline = lyrics.tick();
    }
}

impl Lyrics {
    pub(crate) fn tick(&self) -> Option<Instant> {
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
        if self.0.active.read(|known| *known != view) {
            self.0.active.set(view);
        }
        let shown = if state.discord && now.playing {
            line
        } else {
            None
        };
        self.0.discord.send_if_modified(|current| {
            let differs = *current != shown;
            if differs {
                *current = shown;
            }
            differs
        });
        let comment = self.locate_comments(&mut state, pos, floating);
        drop(state);
        let boundary = comment.map_or(next, |time| earliest(next, time))?;
        if !moving {
            return None;
        }
        let wait = ((boundary - pos) / now.rate.max(0.05)).clamp(0.0, LONGEST);
        Some(Instant::now() + Duration::from_secs_f64(wait) + SLACK)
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
