mod play;
mod rpc;
mod run;
mod types;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{Builder, Event, Slice, Store as AppStore};
use sc_audio::Engine;
use sc_cache::Cache;
use tokio::task::AbortHandle;

use crate::clock::now_ms;
use crate::player::Player;

pub use types::{
    PREVIEW_ENDED_EVENT, PREVIEW_KEY, PlayerPreview, PlayerPreviewEnded, PlayerPreviewKind,
    PlayerPreviewPause, PlayerPreviewPhase, PlayerPreviewPlay, PlayerPreviewStarted,
    PlayerPreviewStop, PlayerPreviewVolume,
};

const SETTLE_MS: u64 = 400;

#[derive(Clone)]
pub(crate) struct Channel(Arc<Shared>);

struct Shared {
    engine: Engine,
    cache: Cache,
    player: Player,
    store: AppStore,
    view: Slice<PlayerPreview>,
    ended: Event<PlayerPreviewEnded>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    epoch: u64,
    owner: Option<PlayerPreviewKind>,
    pending: Option<(u64, PlayerPreviewKind)>,
    live: Option<Live>,
    paused_main: Option<(String, PlayerPreviewKind)>,
    pinned_volume: bool,
}

struct Live {
    urn: String,
    kind: PlayerPreviewKind,
    epoch: u64,
    end_ms: Option<u64>,
}

pub(crate) fn bind(
    app: &mut Builder,
    player: &Player,
    engine: &Engine,
    cache: &Cache,
) -> AbortHandle {
    let channel = Channel(Arc::new(Shared {
        engine: engine.clone(),
        cache: cache.clone(),
        player: player.clone(),
        store: app.store().clone(),
        view: app.slice(PREVIEW_KEY, PlayerPreview::default()),
        ended: app.event(PREVIEW_ENDED_EVENT),
        state: Mutex::new(State::default()),
    }));
    app.provide(channel.clone());
    rpc::register(app);
    let inbox = run::Inbox {
        player: player.subscribe(),
        preview: engine.preview().subscribe(),
    };
    let weak = Arc::downgrade(&channel.0);
    app.runtime().spawn(run::run(weak, inbox)).abort_handle()
}

impl Channel {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn show(&self, view: PlayerPreview) {
        if self.0.view.read(|known| *known != view) {
            self.0.view.set(view);
        }
    }

    fn show_idle(&self) {
        self.show(PlayerPreview::default());
    }

    fn show_live(&self, live: &Live, phase: PlayerPreviewPhase, pos: u64) {
        self.show(PlayerPreview {
            urn: Some(live.urn.clone()),
            kind: Some(live.kind),
            phase,
            pos,
            at: now_ms(),
            end_ms: live.end_ms,
        });
    }
}
