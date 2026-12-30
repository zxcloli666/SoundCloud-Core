mod args;
mod config;
mod engine;
mod failure;
mod http;
pub mod legacy;
mod library_types;
mod matcher;
mod matcher_finder;
mod request_types;
mod rpc;
mod save;
mod source;
mod stored;
mod stored_session;
mod sync_append;
mod sync_plan;
mod sync_run;
mod sync_tokens;
mod sync_types;
mod text;
mod types;

#[cfg(test)]
mod matcher_tests;
#[cfg(test)]
mod sync_plan_tests;

use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_library::Library;
use sc_net::Net;
use sc_notify::Notifier;
use sc_settings::SettingsHandle;
use sc_store::{Doc, Error as StoreError, Migrations, Store};

use crate::engine::{Inner, RuntimeState};
use crate::stored::StoredImport;
use crate::stored_session::StoredSessionDoc;

pub use args::{
    ImportDetectArg, ImportFindTracksArg, ImportIdArg, ImportSetMatchArg, ImportSpotifyLibraryArg,
    ImportSyncEnableArg, ImportSyncReconnectArg, ImportTextArg, ImportVkLibraryArg,
    ImportYmLibraryArg,
};
pub use config::{
    Clock, DEFAULT_SPOTIFY, DEFAULT_SPOTIFY_API, DEFAULT_VK, DEFAULT_YANDEX, DEFAULT_YOUTUBE,
    Endpoints, LEGACY_ACCOUNT, MemoryVault, SystemClock, Timing, TokenVault,
};
pub use engine::{
    CHUNK_FAMILY, HISTORY_KEY, Import, MISSED_KEY, NOTICE_EVENT, STATE_KEY, SYNC_KEY,
};
pub use failure::{ImportFailure, ImportFailureAction, ImportFailureCode};
pub use matcher::CHUNK_SIZE;
pub use matcher_finder::finder_query;
pub use source::spotify_api::clean_token as clean_spotify_token;
pub use source::vk::clean_token as clean_vk_token;
pub use source::ym::clean_token;
pub use source::{ExtList, ExtTrack, Source, detect};
pub use sync_plan::{
    AppendStep, ChunkSlot, Ledger, PLAYLIST_LIMIT, appendable, backoff_ms, chunk_index_of,
    chunk_title, fresh, key, plan_append, reconcile, syncable,
};
pub use sync_types::{
    ImportHistoryEntry, ImportNotice, ImportSyncEntry, ImportSyncSource, ImportSyncState,
    ImportSyncTarget,
};
pub use text::plural_suffix;
pub use types::{
    DestinationMode, ImportDestination, ImportDestinationPatch, ImportFilePreview, ImportKind,
    ImportPendingCreate, ImportPendingState, ImportPhase, ImportPlaylist, ImportPrefill,
    ImportProgress, ImportRequest, ImportResult, ImportRow, ImportRowChunk, ImportSourceKind,
    ImportStage, ImportState, ImportTab, SpotifyLibrary, SpotifyPlaylistInfo, TextPreview,
    VkLibrary, VkPlaylistInfo, YmLibrary, YmPlaylistInfo,
};

const DOC_NAME: &str = "import";
const SESSION_DOC_NAME: &str = "import_session";
const DOC_VERSION: u32 = 1;

pub struct Deps {
    pub store: Store,
    pub net: Net,
    pub api: Api,
    pub auth: Auth,
    pub library: Library,
    pub settings: SettingsHandle,
    pub notifier: Arc<dyn Notifier>,
    pub vault: Arc<dyn TokenVault>,
    pub clock: Arc<dyn Clock>,
    pub endpoints: Endpoints,
    pub timing: Timing,
}

fn open_main(
    store: &Store,
    data_dir: &std::path::Path,
    vault: &dyn TokenVault,
) -> Result<Doc<StoredImport>, StoreError> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<StoredImport>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if existed {
        return Ok(doc);
    }
    let Some(imported) = legacy::import_main(data_dir) else {
        doc.set(StoredImport::default());
        return Ok(doc);
    };
    if let Some(token) = &imported.ym_token {
        move_legacy_token(vault, token, imported.token_file.as_deref());
    }
    doc.set(imported.stored);
    Ok(doc)
}

fn move_legacy_token(vault: &dyn TokenVault, token: &str, file: Option<&std::path::Path>) {
    if let Err(error) = vault.save(LEGACY_ACCOUNT, token) {
        tracing::warn!(
            "[Import] moving the legacy token to the vault failed, it stays in the old file: {error}"
        );
        return;
    }
    if let Some(file) = file
        && let Err(error) = legacy::remove_token(file)
    {
        tracing::warn!("[Import] removing the legacy token from the old file failed: {error}");
    }
}

fn open_session(
    store: &Store,
    data_dir: &std::path::Path,
) -> Result<(Doc<StoredSessionDoc>, bool), StoreError> {
    let existed = store
        .root()
        .join(format!("{SESSION_DOC_NAME}.json"))
        .exists();
    let doc = store.doc_with::<StoredSessionDoc>(SESSION_DOC_NAME, Migrations::new(DOC_VERSION))?;
    let mut adopt = false;
    if !existed {
        let session = legacy::import_session(data_dir);
        adopt = session.is_some();
        doc.set(StoredSessionDoc {
            sessions: session.into_iter().collect(),
        });
    }
    Ok((doc, adopt))
}

pub fn register(app: &mut Builder, deps: Deps) -> Result<Import, StoreError> {
    let data_dir = app.config().data_dir.clone();
    let doc = open_main(&deps.store, &data_dir, &*deps.vault)?;
    let (session_doc, adopt_session) = open_session(&deps.store, &data_dir)?;
    if adopt_session {
        doc.update(|stored| stored.adopt = true);
    }
    let premium = deps.auth.premium();

    let state_slice = app.slice(STATE_KEY, ImportState::default());
    let history_slice = app.slice(HISTORY_KEY, Vec::new());
    let sync_slice = app.slice(
        SYNC_KEY,
        ImportSyncState {
            entries: Vec::new(),
            running: None,
            enabling: None,
            ym_connected: false,
            premium,
        },
    );
    let missed_slice = app.slice(MISSED_KEY, Vec::<usize>::new());
    let chunks = app.family(CHUNK_FAMILY);
    let notice = app.event(NOTICE_EVENT);

    let runtime_state = RuntimeState {
        premium,
        ..RuntimeState::default()
    };

    let import = Import(Arc::new(Inner {
        net: deps.net,
        api: deps.api,
        auth: deps.auth,
        library: deps.library,
        settings: deps.settings,
        notifier: deps.notifier,
        picker: app.ports().picker.clone(),
        vault: deps.vault,
        clock: deps.clock,
        endpoints: deps.endpoints,
        timing: deps.timing,
        runtime: app.runtime().clone(),
        doc,
        session_doc,
        state_slice,
        history_slice,
        sync_slice,
        missed_slice,
        chunks,
        notice,
        state: Mutex::new(runtime_state),
        tasks: Mutex::new(Vec::new()),
    }));

    import.watch_account(app.store());
    import.watch_library_sync(app.store());
    import.watch_auth();
    import.start_sync_loop();
    app.provide(import.clone());
    rpc::register_methods(app);
    Ok(import)
}
