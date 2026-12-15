use std::sync::{Mutex, PoisonError, Weak};
use std::time::Duration;

use sc_app::Change;
use sc_cache::DOWNLOAD_PREFIX;
use sc_settings::Settings;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::broadcast::{
    self,
    error::{RecvError, TryRecvError},
};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};

use super::job::Loaded;
use super::listened::HistoryOutcome;
use super::load::Plan;
use super::race::Stage;
use super::{Deck, settings_of};
use crate::event::PlayerEvent;
use crate::view::QUEUE_KEY;

const IDLE: Duration = Duration::from_secs(3600);

pub(crate) struct Inbox {
    pub player: broadcast::Receiver<PlayerEvent>,
    pub engine: broadcast::Receiver<sc_audio::Event>,
    pub bus: broadcast::Receiver<Change>,
    pub jobs: mpsc::UnboundedReceiver<Msg>,
}

pub(crate) enum Msg {
    Downloading {
        epoch: u64,
    },
    Gating {
        epoch: u64,
    },
    Race {
        epoch: u64,
        stage: Stage,
    },
    Done {
        epoch: u64,
        result: Result<Loaded, String>,
    },
    History {
        token: u64,
        outcome: HistoryOutcome,
    },
    Searched {
        epoch: u64,
        plan: Plan,
        found: bool,
    },
    Fresh {
        urn: String,
        patches: Vec<Value>,
    },
    ServersDown {
        urn: String,
    },
}

pub(crate) async fn run(weak: Weak<Mutex<Deck>>, mut inbox: Inbox) {
    let (period, synced) = {
        let Some(cell) = weak.upgrade() else {
            return;
        };
        let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
        deck.start();
        (deck.pace.tick, deck.kit.engine.clock_synced())
    };
    let mut tick = interval(period);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let deadline = {
            let Some(cell) = weak.upgrade() else {
                return;
            };
            let deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
            deck.deadline().unwrap_or_else(|| Instant::now() + IDLE)
        };
        tokio::select! {
            biased;
            event = inbox.player.recv() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                match event {
                    Ok(event) => {
                        sync_bus(&mut deck, &mut inbox.bus);
                        deck.on_player(event);
                    }
                    Err(RecvError::Lagged(_)) => {
                        let (rx, seek_seq) = deck.kit.player.subscribe_deck();
                        inbox.player = rx;
                        deck.resync(seek_seq);
                    }
                    Err(RecvError::Closed) => return,
                }
            }
            event = inbox.engine.recv() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                match event {
                    Ok(event) => deck.on_engine(event),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
            () = synced.notified() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                deck.align_clock_start();
            }
            Some(msg) = inbox.jobs.recv() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                deck.on_msg(msg);
            }
            change = inbox.bus.recv() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                match change {
                    Ok(Change::Slice(slice)) => deck.on_slice(&slice.key, &slice.value),
                    Ok(Change::Event(_)) => {}
                    Err(RecvError::Lagged(_)) => {
                        let settings = settings_of(&deck.kit.player.0.app_store);
                        deck.on_settings(settings);
                    }
                    Err(RecvError::Closed) => return,
                }
            }
            _ = tick.tick() => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                deck.on_tick();
            }
            () = sleep_until(deadline) => {
                let Some(cell) = weak.upgrade() else {
                    return;
                };
                let mut deck = cell.lock().unwrap_or_else(PoisonError::into_inner);
                deck.on_deadline();
            }
        }
    }
}

fn sync_bus(deck: &mut Deck, bus: &mut broadcast::Receiver<Change>) {
    loop {
        match bus.try_recv() {
            Ok(Change::Slice(slice)) => deck.on_slice(&slice.key, &slice.value),
            Ok(Change::Event(_)) => {}
            Err(TryRecvError::Lagged(_)) => {
                let settings = settings_of(&deck.kit.player.0.app_store);
                deck.on_settings(settings);
            }
            Err(TryRecvError::Empty | TryRecvError::Closed) => break,
        }
    }
}

impl Deck {
    fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Downloading { epoch } => self.on_downloading(epoch),
            Msg::Gating { epoch } => self.on_gating(epoch),
            Msg::Race { epoch, stage } => self.on_race(epoch, stage),
            Msg::Done { epoch, result } => self.on_done(epoch, result),
            Msg::History { token, outcome } => self.on_history(token, outcome),
            Msg::Searched { epoch, plan, found } => self.on_searched(epoch, plan, found),
            Msg::Fresh { urn, patches } => self.on_fresh(&urn, patches),
            Msg::ServersDown { urn } => self.on_servers_down(&urn),
        }
    }

    fn on_slice(&mut self, key: &str, value: &Value) {
        if key == sc_settings::SLICE_KEY {
            if let Ok(settings) = Settings::deserialize(value) {
                self.on_settings(settings);
            }
        } else if key == QUEUE_KEY {
            if self.current.is_some() {
                self.schedule_preload();
            }
        } else if let Some(urn) = key.strip_prefix(DOWNLOAD_PREFIX) {
            self.on_progress(urn, value);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        [
            self.watchdog.deadline,
            self.loading.as_ref().and_then(|loading| loading.slow_at),
            self.preload_at,
            self.seek.as_ref().map(|seek| seek.at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn on_deadline(&mut self) {
        let now = Instant::now();
        if self.watchdog.deadline.is_some_and(|at| at <= now) {
            self.watchdog.deadline = None;
            self.on_stuck();
        }
        if let Some(loading) = &mut self.loading
            && loading.slow_at.is_some_and(|at| at <= now)
        {
            loading.slow_at = None;
            self.on_slow();
        }
        if self.preload_at.is_some_and(|at| at <= now) {
            self.preload_at = None;
            self.preload_now();
        }
        if self.seek.as_ref().is_some_and(|seek| seek.at <= now) {
            self.flush_seek();
        }
    }
}
