use std::sync::{Arc, Weak};

use sc_api::Hosts;
use sc_app::Change;
use sc_auth::AuthChange;
use sc_player::{NOW_KEY, PlayerClock, PlayerEvent};
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::sync::{Notify, watch};
use tokio::time::sleep_until;

use crate::lyrics::{Inner, Lyrics};

pub(crate) async fn run(
    weak: Weak<Inner>,
    wake: Arc<Notify>,
    mut auth: Receiver<AuthChange>,
    mut hosts: watch::Receiver<Hosts>,
    mut drawing: watch::Receiver<bool>,
) {
    let mut reachable = hosts.borrow().reachable;
    let mut shown = *drawing.borrow_and_update();
    let (mut known, mut deadline, mut bus, mut events, mut clock) = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let lyrics = Lyrics(inner);
        let known = lyrics.user();
        let discord = lyrics.discord_enabled();
        let bus = shown.then(|| lyrics.0.store.bus().subscribe());
        let events = (shown || discord).then(|| lyrics.0.player.subscribe());
        let clock = (shown || discord).then(|| lyrics.0.player.watch_clock());
        lyrics.flush_soon();
        let out = lyrics.tick();
        drop(lyrics);
        out.publish();
        (known, out.deadline, bus, events, clock)
    };
    loop {
        let timer = async {
            match deadline {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        let bus_recv = async {
            match bus.as_mut() {
                Some(rx) => rx.recv().await,
                None => std::future::pending().await,
            }
        };
        let event_recv = async {
            match events.as_mut() {
                Some(rx) => rx.recv().await,
                None => std::future::pending().await,
            }
        };
        let clock_recv = async {
            match clock.as_mut() {
                Some(rx) => rx.changed().await,
                None => std::future::pending().await,
            }
        };
        enum Step {
            Slice(Arc<str>),
            StaleComments,
            Flush,
            HostChanged,
            DrawingChanged,
            Tick,
        }
        let step = tokio::select! {
            change = bus_recv => match change {
                Ok(Change::Slice(slice)) => Step::Slice(slice.key),
                Ok(Change::Event(_)) => continue,
                Err(RecvError::Lagged(_)) => Step::StaleComments,
                Err(RecvError::Closed) => return,
            },
            event = event_recv => match event {
                Ok(
                    PlayerEvent::Track(_)
                    | PlayerEvent::Playing(_)
                    | PlayerEvent::Seek(_)
                    | PlayerEvent::Align(_)
                    | PlayerEvent::Replay
                    | PlayerEvent::Speed { .. }
                    | PlayerEvent::Clear
                    | PlayerEvent::Ended(_),
                )
                | Err(RecvError::Lagged(_)) => Step::Tick,
                Ok(_) => continue,
                Err(RecvError::Closed) => return,
            },
            changed = clock_recv => {
                if changed.is_err() {
                    return;
                }
                Step::Tick
            }
            changed = drawing.changed() => {
                if changed.is_err() {
                    return;
                }
                Step::DrawingChanged
            }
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
                    let own = matches!(&*key, NOW_KEY | sc_settings::SLICE_KEY);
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
                Step::DrawingChanged => {
                    let next_shown = *drawing.borrow_and_update();
                    if next_shown && !shown {
                        lyrics.on_show();
                    } else if !next_shown && shown {
                        lyrics.on_hide();
                    }
                    shown = next_shown;
                }
                Step::Tick => {}
            }
            let discord = lyrics.discord_enabled();
            sync_channels(&lyrics, shown, discord, &mut bus, &mut events, &mut clock);
            lyrics.tick()
        };
        out.publish();
        deadline = out.deadline;
    }
}

fn sync_channels(
    lyrics: &Lyrics,
    shown: bool,
    discord: bool,
    bus: &mut Option<Receiver<Change>>,
    events: &mut Option<Receiver<PlayerEvent>>,
    clock: &mut Option<watch::Receiver<PlayerClock>>,
) {
    if shown {
        if bus.is_none() {
            *bus = Some(lyrics.0.store.bus().subscribe());
        }
    } else {
        *bus = None;
    }
    if shown || discord {
        if events.is_none() {
            *events = Some(lyrics.0.player.subscribe());
        }
        if clock.is_none() {
            *clock = Some(lyrics.0.player.watch_clock());
        }
    } else {
        *events = None;
        *clock = None;
    }
}
