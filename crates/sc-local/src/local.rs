use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use sc_app::{Builder, Event, Family, FilePicker, Opener, Slice};
use sc_i18n::Lang;
use sc_model::Track;
use sc_player::Player;
use sc_store::{Doc, Error as StoreError, Store};
use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::Mutex as AsyncMutex;

use crate::covers::covers_dir;
use crate::fs::{LocalFs, StdFs};
use crate::model::{
    build_library_view, build_playlist_item, build_track_item, local_urn, normalize_id,
    track_to_model,
};
use crate::scan::ScanLimits;
use crate::stored::{self, Stored};
use crate::text::{language_loop, language_of};
use crate::types::{
    LocalImportResult, LocalImportState, LocalLibraryView, LocalPlaylistItem, LocalTrackItem,
    LocalViewState,
};
use crate::view::{ViewControls, build_view_state};

pub const LIBRARY_KEY: &str = "local.library";
pub const VIEW_KEY: &str = "local.view";
pub const IMPORT_KEY: &str = "local.import";
pub const TRACK_FAMILY: &str = "local_track:";
pub const PLAYLIST_FAMILY: &str = "local_playlist:";
pub const IMPORTED_EVENT: &str = "local.imported";

pub struct Deps {
    pub fs: Arc<dyn LocalFs>,
    pub player: Option<Player>,
    pub check_on_start: bool,
    pub limits: ScanLimits,
}

impl Default for Deps {
    fn default() -> Self {
        Self {
            fs: Arc::new(StdFs),
            player: None,
            check_on_start: true,
            limits: ScanLimits::default(),
        }
    }
}

#[derive(Clone)]
pub struct Local(pub(crate) Arc<Inner>);

pub(crate) struct State {
    pub stored: Stored,
    pub missing: HashSet<String>,
    pub controls: ViewControls,
    pub import: LocalImportState,
    pub lang: Lang,
    pub import_seq: u64,
    pub rev: u64,
    pub track_rev: HashMap<String, u64>,
    pub cover_rev: HashMap<String, u64>,
    pub excluded_rev: HashMap<String, u64>,
}

impl State {
    pub(crate) fn touch_track(&mut self, id: &str) -> u64 {
        self.rev += 1;
        let next = self.rev;
        self.track_rev.insert(id.to_string(), next);
        next
    }

    pub(crate) fn bump_cover_rev(&mut self, id: &str) -> u64 {
        self.rev += 1;
        let next = self.rev;
        self.cover_rev.insert(id.to_string(), next);
        next
    }

    pub(crate) fn note_excluded(&mut self, path_key: String) {
        self.rev += 1;
        self.excluded_rev.insert(path_key, self.rev);
    }
}

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub doc: Doc<Stored>,
    pub fs: Arc<dyn LocalFs>,
    pub picker: Arc<dyn FilePicker>,
    pub opener: Arc<dyn Opener>,
    pub player: Option<Player>,
    pub covers_dir: PathBuf,
    pub limits: ScanLimits,
    pub runtime: Handle,
    pub scan_lock: Arc<AsyncMutex<()>>,
    pub cover_lock: Arc<Mutex<()>>,
    pub library: Slice<LocalLibraryView>,
    pub view: Slice<LocalViewState>,
    pub import: Slice<LocalImportState>,
    pub tracks: Family<LocalTrackItem>,
    pub playlists: Family<LocalPlaylistItem>,
    pub imported: Event<LocalImportResult>,
}

impl Local {
    pub(crate) fn start(app: &mut Builder, store: &Store, deps: Deps) -> Result<Self, StoreError> {
        let data_dir = app.config().data_dir.clone();
        let doc = stored::open(store, &data_dir)?;
        let stored = doc.get();
        let lang = language_of(app.store());

        let initial_library = build_library_view(&stored, &HashSet::new());
        let controls = ViewControls::default();
        let initial_view = build_view_state(&stored, &HashSet::new(), &controls, lang);

        let library = app.slice(LIBRARY_KEY, initial_library);
        let view = app.slice(VIEW_KEY, initial_view);
        let import = app.slice(IMPORT_KEY, LocalImportState::default());
        let tracks = app.family(TRACK_FAMILY);
        let playlists = app.family(PLAYLIST_FAMILY);
        let imported = app.event(IMPORTED_EVENT);

        for track in stored.tracks.values() {
            let item = build_track_item(track, false, lang);
            let key = item.urn.clone();
            tracks.set(&key, item);
        }
        for playlist in &stored.playlists {
            let item = build_playlist_item(playlist, &stored);
            let key = item.id.clone();
            playlists.set(&key, item);
        }

        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                stored,
                missing: HashSet::new(),
                controls,
                import: LocalImportState::default(),
                lang,
                import_seq: 0,
                rev: 0,
                track_rev: HashMap::new(),
                cover_rev: HashMap::new(),
                excluded_rev: HashMap::new(),
            }),
            doc,
            fs: deps.fs,
            picker: app.ports().picker.clone(),
            opener: app.ports().opener.clone(),
            player: deps.player,
            covers_dir: covers_dir(&data_dir),
            limits: deps.limits,
            runtime: app.runtime().clone(),
            scan_lock: Arc::new(AsyncMutex::new(())),
            cover_lock: Arc::new(Mutex::new(())),
            library,
            view,
            import,
            tracks,
            playlists,
            imported,
        });
        let local = Self(inner);
        local.refresh_player_tracks();

        let weak = Arc::downgrade(&local.0);
        let app_store = app.store().clone();
        let changes = app_store.bus().subscribe();
        app.runtime().spawn(language_loop(weak, app_store, changes));

        if deps.check_on_start && !local.lock().stored.tracks.is_empty() {
            let check = local.clone();
            app.runtime().spawn(async move {
                let _ = check.check_missing().await;
            });
        }

        Ok(local)
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.doc.flush().await
    }

    pub fn track_model(&self, id_or_urn: &str) -> Option<Track> {
        let state = self.lock();
        let id = normalize_id(id_or_urn);
        let track = state.stored.tracks.get(id)?;
        Some(track_to_model(track, state.lang))
    }

    pub fn cover_path(&self, id_or_urn: &str) -> Option<PathBuf> {
        let name = {
            let state = self.lock();
            let id = normalize_id(id_or_urn);
            state.stored.tracks.get(id)?.cover.clone()?
        };
        crate::covers::checked_cover(&self.0.covers_dir, &name).map(|(_, path)| path)
    }

    pub(crate) fn persist_and_sync(&self, state: &mut State, save_doc: bool) {
        if save_doc {
            self.0.doc.set(state.stored.clone());
        }
        self.sync_slices(state);
    }

    pub(crate) fn sync_slices(&self, state: &mut State) {
        let library = build_library_view(&state.stored, &state.missing);
        let view = build_view_state(&state.stored, &state.missing, &state.controls, state.lang);
        state.controls.playlist_id = view.playlist_id.clone();
        state.controls.selected_urns = view.selected_urns.clone();

        let live_urns: HashSet<String> =
            state.stored.tracks.keys().map(|id| local_urn(id)).collect();
        for existing in self.0.tracks.ids() {
            if !live_urns.contains(&existing) {
                self.0.tracks.remove(&existing);
            }
        }
        for (id, track) in &state.stored.tracks {
            let item = build_track_item(track, state.missing.contains(id), state.lang);
            let key = item.urn.clone();
            put_family(&self.0.tracks, &key, item);
        }

        let live_playlists: HashSet<&str> = state
            .stored
            .playlists
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        for existing in self.0.playlists.ids() {
            if !live_playlists.contains(existing.as_str()) {
                self.0.playlists.remove(&existing);
            }
        }
        for playlist in &state.stored.playlists {
            let item = build_playlist_item(playlist, &state.stored);
            let key = item.id.clone();
            put_family(&self.0.playlists, &key, item);
        }

        put_slice(&self.0.library, library);
        put_slice(&self.0.view, view);
    }

    pub(crate) fn sync_view_only(&self, state: &mut State) {
        let view = build_view_state(&state.stored, &state.missing, &state.controls, state.lang);
        state.controls.playlist_id = view.playlist_id.clone();
        state.controls.selected_urns = view.selected_urns.clone();
        put_slice(&self.0.view, view);
    }

    pub(crate) fn edit_import(&self, change: impl FnOnce(&mut LocalImportState)) {
        let mut state = self.lock();
        change(&mut state.import);
        put_slice(&self.0.import, state.import.clone());
    }

    pub(crate) fn set_language(&self, lang: Lang) {
        let changed = {
            let mut state = self.lock();
            if state.lang == lang {
                false
            } else {
                state.lang = lang;
                self.sync_slices(&mut state);
                true
            }
        };
        if changed {
            self.refresh_player_tracks();
        }
    }
}

pub(crate) fn put_slice<T: PartialEq + Serialize>(slice: &Slice<T>, next: T) {
    if slice.read(|cur| *cur != next) {
        slice.set(next);
    }
}

pub(crate) fn put_family<T: PartialEq + Serialize>(family: &Family<T>, id: &str, next: T) {
    if family.read(id, |cur| *cur != next).unwrap_or(true) {
        family.set(id, next);
    }
}
