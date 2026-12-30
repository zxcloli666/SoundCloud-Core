mod account;
mod actions;
mod drops;
mod libraries;
mod pending_watch;
mod publish;
mod run;
mod save_history;
mod save_job;
mod session;
mod state;
mod sync;
mod sync_exec;
mod sync_watch;
mod vault;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_api::Api;
use sc_app::{Event, Family, FilePicker, Slice};
use sc_auth::Auth;
use sc_i18n::Lang;
use sc_library::Library;
use sc_net::Net;
use sc_notify::Notifier;
use sc_settings::SettingsHandle;
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

use crate::config::{Clock, Endpoints, Timing, TokenVault};
use crate::failure::ImportFailureCode;
use crate::stored::StoredImport;
use crate::stored_session::StoredSessionDoc;
use crate::sync_types::{ImportHistoryEntry, ImportNotice, ImportSyncState};
use crate::types::{ImportRowChunk, ImportState};

pub(crate) use state::RuntimeState;

pub const STATE_KEY: &str = "import.state";
pub const HISTORY_KEY: &str = "import.history";
pub const SYNC_KEY: &str = "import.sync";
pub const MISSED_KEY: &str = "import.missed";
pub const CHUNK_FAMILY: &str = "import_chunk:";
pub const NOTICE_EVENT: &str = "import.notice";

pub(crate) const LIKES_TITLE: &str = "Yandex Music";
pub(crate) const SPOTIFY_LIKES_TITLE: &str = "Spotify";
pub(crate) const VK_LIKES_TITLE: &str = "VK Music";
pub(crate) const MAX_TITLE_LENGTH: usize = 100;

pub(crate) struct Inner {
    pub net: Net,
    pub api: Api,
    pub auth: Auth,
    pub library: Library,
    pub settings: SettingsHandle,
    pub notifier: Arc<dyn Notifier>,
    pub picker: Arc<dyn FilePicker>,
    pub vault: Arc<dyn TokenVault>,
    pub clock: Arc<dyn Clock>,
    pub endpoints: Endpoints,
    pub timing: Timing,
    pub runtime: Handle,
    pub doc: Doc<StoredImport>,
    pub session_doc: Doc<StoredSessionDoc>,
    pub state_slice: Slice<ImportState>,
    pub history_slice: Slice<Vec<ImportHistoryEntry>>,
    pub sync_slice: Slice<ImportSyncState>,
    pub missed_slice: Slice<Vec<usize>>,
    pub chunks: Family<ImportRowChunk>,
    pub notice: Event<ImportNotice>,
    pub state: Mutex<RuntimeState>,
    pub tasks: Mutex<Vec<AbortHandle>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(timer) = state.persist_timer.take() {
                timer.abort();
            }
            if let Some(save) = state.save_task.take() {
                save.abort();
            }
        }
        if let Ok(tasks) = self.tasks.lock() {
            for handle in tasks.iter() {
                handle.abort();
            }
        }
    }
}

#[derive(Clone)]
pub struct Import(pub(crate) Arc<Inner>);

impl Import {
    pub fn state(&self) -> ImportState {
        self.0.state_slice.get()
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, RuntimeState> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn lang(&self) -> Lang {
        let code = self.0.settings.read(|s| s.language.code());
        Lang::parse(code)
    }

    pub(crate) fn track_task(&self, handle: AbortHandle) {
        self.0
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
    }
}

pub(crate) fn code_str(code: ImportFailureCode) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string())
}
