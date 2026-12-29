mod clock;
mod copy;
mod crossfade;
mod done;
mod ended;
mod fresh;
mod history;
mod job;
mod listened;
mod load;
mod local;
mod notice;
mod preload;
mod race;
mod run;
mod sound;
mod stream;
pub(crate) mod taste;
mod text;
mod transport;
mod watchdog;

#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod copy_tests;
#[cfg(test)]
mod listened_tests;

use std::collections::HashSet;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sc_app::{App, Builder, Event, Slice};
use sc_audio::{Crossfade, Engine};
use sc_auth::Auth;
use sc_cache::Cache;
use sc_rpc::RpcError;
use sc_scrobble::Scrobbler;
use sc_settings::Settings;
use serde::Deserialize;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::player::Player;
use crate::types::Action;

pub use local::LocalFiles;
pub use notice::{DECK_KEY, NOTICE_EVENT, NoticeKind, PlayerDeck, PlayerNotice};
pub(crate) use transport::gain;

use copy::Copies;
use job::Kit;
use listened::Meter;
use load::{Current, Loading};
use run::Inbox;
use taste::PendingSeek;
use watchdog::Watchdog;

pub struct Parts {
    pub engine: Engine,
    pub cache: Cache,
    pub auth: Auth,
    pub scrobbler: Option<Scrobbler>,
    pub local: Option<Arc<dyn LocalFiles>>,
    pub pace: Pace,
}

#[derive(Clone, Debug)]
pub struct Pace {
    pub tick: Duration,
    pub preload_delay: Duration,
    pub copy_race: Duration,
    pub slow_load: Duration,
    pub seek_report: Duration,
    pub stuck: Option<Duration>,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            tick: Duration::from_millis(250),
            preload_delay: Duration::from_millis(800),
            copy_race: Duration::from_secs(10),
            slow_load: Duration::from_secs(60),
            seek_report: Duration::from_millis(700),
            stuck: None,
        }
    }
}

pub(crate) struct Deck {
    pub kit: Kit,
    pub auth: Auth,
    pub scrobbler: Option<Scrobbler>,
    pub pace: Pace,
    pub view: Slice<PlayerDeck>,
    pub notices: Event<PlayerNotice>,
    pub settings: Settings,
    pub loading: Option<Loading>,
    pub current: Option<Current>,
    pub awaiting_engine: bool,
    pub pos: f64,
    pub ended: Option<String>,
    pub crossfade: Option<(u64, Crossfade)>,
    pub crossfade_checked: u64,
    pub forward_seek: Option<u64>,
    pub watchdog: Watchdog,
    pub healed: HashSet<String>,
    pub meter: Meter,
    pub history_token: u64,
    pub seek: Option<PendingSeek>,
    pub seek_seq: u64,
    pub preload_at: Option<Instant>,
    pub born: Instant,
}

impl Player {
    pub fn playing(&self) -> watch::Receiver<Option<String>> {
        self.0.playing.subscribe()
    }
}

struct DeckSlot {
    deck: Arc<Mutex<Deck>>,
    tasks: Vec<AbortHandle>,
}

impl DeckSlot {
    fn cancel_load(&self) {
        self.deck
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .cancel_load();
    }
}

impl Drop for DeckSlot {
    fn drop(&mut self) {
        for task in self.tasks.drain(..) {
            task.abort();
        }
    }
}

pub fn bind(app: &mut Builder, player: &Player, parts: Parts) {
    let output_task =
        crate::output::bind(app, player, &parts.engine).expect("the output doc opens");
    let preview_task = crate::preview::bind(app, player, &parts.engine, &parts.cache);
    let spectrum_task = crate::spectrum::bind(app, &parts.engine);
    let (tx, jobs) = mpsc::unbounded_channel();
    let (player_rx, seek_seq) = player.subscribe_deck();
    let inbox = Inbox {
        player: player_rx,
        engine: parts.engine.subscribe(),
        bus: app.store().bus().subscribe(),
        jobs,
    };
    let auth_token = parts.auth.token();
    let deck = Deck {
        kit: Kit {
            player: player.clone(),
            engine: parts.engine,
            cache: parts.cache,
            copies: Copies::default(),
            local: parts.local,
            epoch: Arc::new(AtomicU64::new(0)),
            tx,
        },
        auth: parts.auth,
        scrobbler: parts.scrobbler,
        pace: parts.pace,
        view: app.slice(DECK_KEY, PlayerDeck::default()),
        notices: app.event(NOTICE_EVENT),
        settings: settings_of(app.store()),
        loading: None,
        current: None,
        awaiting_engine: false,
        pos: 0.0,
        ended: None,
        crossfade: None,
        crossfade_checked: 0,
        forward_seek: None,
        watchdog: Watchdog::default(),
        healed: HashSet::new(),
        meter: Meter::default(),
        history_token: 0,
        seek: None,
        seek_seq,
        preload_at: None,
        born: Instant::now(),
    };
    let deck = Arc::new(Mutex::new(deck));
    let weak = Arc::downgrade(&deck);
    let deck_task = app.runtime().spawn(run::run(weak, inbox)).abort_handle();
    let auth_task = app
        .runtime()
        .spawn(watch_auth_telemetry(player.downgrade(), auth_token))
        .abort_handle();
    app.provide(DeckSlot {
        deck,
        tasks: vec![
            deck_task,
            auth_task,
            output_task,
            preview_task,
            spectrum_task,
        ],
    });
    app.method("player.cancel_load", |app: App, _: ()| async move {
        if app.state::<Player>().allowed(Action::Control) {
            app.state::<DeckSlot>().cancel_load();
        }
        Ok::<_, RpcError>(())
    });
}

pub(crate) fn settings_of(store: &sc_app::Store) -> Settings {
    store
        .get(sc_settings::SLICE_KEY)
        .and_then(|slice| Settings::deserialize(&*slice.value).ok())
        .unwrap_or_default()
}

async fn watch_auth_telemetry(
    weak: crate::player::PlayerWeak,
    mut token: watch::Receiver<Option<String>>,
) {
    let _ = token.borrow_and_update();
    while token.changed().await.is_ok() {
        if token.borrow_and_update().is_some()
            && let Some(player) = weak.upgrade()
        {
            player.0.telemetry.on_online_success();
        }
    }
}
