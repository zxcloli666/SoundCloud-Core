mod file;
mod finish;
mod handle;
mod history;
mod model;
mod ports;
mod rpc;
mod runner;
mod wire;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Migrations, Store};

use crate::handle::{ActiveSession, Inner};

pub use handle::Recognize;
pub use history::{DEDUP_WINDOW_MS, HISTORY_LIMIT};
pub use model::{
    RecognizeFileArgs, RecognizeHistory, RecognizeHistoryItem, RecognizeHistoryRemoveArgs,
    RecognizeMatch, RecognizeNotice, RecognizeNoticeKind, RecognizeOpenSettingsArgs,
    RecognizePhase, RecognizeSource, RecognizeStartArgs, RecognizeState,
};
pub use ports::{
    AudioCapturePort, CaptureCaps, CaptureError, CaptureSource, CaptureStream,
    ChannelCaptureStream, NoCapturePort, PcmChunk,
};
pub use wire::{RecognizeRequest, RecognizeResponse, RecognizeResponseStatus, RecognizeTiming};

pub const STATE_KEY: &str = "recognize.state";
pub const HISTORY_KEY: &str = "recognize.history";
pub const LEVEL_STREAM: &str = "recognize.level";
pub const NOTICE_EVENT: &str = "recognize.notice";

const DOC_NAME: &str = "recognize";
const DOC_VERSION: u32 = 1;

pub struct RecognizeDeps {
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub capture: Arc<dyn AudioCapturePort>,
    pub timing: RecognizeTiming,
}

impl RecognizeDeps {
    pub fn new(
        api: Api,
        auth: Auth,
        player: Player,
        settings: SettingsHandle,
        capture: Arc<dyn AudioCapturePort>,
    ) -> Self {
        Self {
            api,
            auth,
            player,
            settings,
            capture,
            timing: RecognizeTiming::default(),
        }
    }
}

pub fn register(
    app: &mut Builder,
    store: &Store,
    deps: RecognizeDeps,
) -> Result<Recognize, StoreError> {
    let doc = store.doc_with::<RecognizeHistory>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    let caps = deps.capture.capabilities();
    let initial_state = RecognizeState::idle(caps);
    let initial_history = doc.get();

    let inner = Inner {
        state: app.slice(STATE_KEY, initial_state),
        history: app.slice(HISTORY_KEY, initial_history),
        level: app.stream(LEVEL_STREAM),
        notice: app.event(NOTICE_EVENT),
        doc,
        api: deps.api,
        auth: deps.auth,
        player: deps.player,
        settings: deps.settings,
        capture: deps.capture,
        timing: deps.timing,
        runtime: app.runtime().clone(),
        active: Mutex::new(ActiveSession::default()),
    };

    let recognize = Recognize::from_inner(Arc::new(inner));
    app.provide(recognize.clone());
    rpc::register_methods(app);
    Ok(recognize)
}
