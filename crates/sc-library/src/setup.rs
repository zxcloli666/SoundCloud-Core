use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_cache::Cache;
use sc_notify::{NoopNotifier, Notifier};
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Store};
use serde::Serialize;
use tokio::sync::Notify;

use crate::discovery::{home, releases, releases_notify, search};
use crate::edits::cover::COVER_FAMILY;
use crate::entities::Entities;
use crate::export::EXPORT_KEY;
use crate::filters::Matcher;
use crate::filters::blocked::{self, BLOCKED_KEY};
use crate::keys::LIST_FAMILY;
use crate::library::{Inner, Library, SortPrefs, Timing};
use crate::notice::NOTICE_EVENT;
use crate::reactions::comments::COMMENT_LIKE_FAMILY;
use crate::reactions::moments::MOMENTS_FAMILY;
use crate::reactions::{COUNTS_KEY, OWNED_KEY, Owned, REACTION_FAMILY, ReactionCounts};
use crate::status::{SYNC_KEY, SyncView};
use crate::upload::{UPLOAD_DRAFT_KEY, UPLOAD_FAMILY, UPLOADS_KEY, UploadDraft};
use crate::{legacy, listen, rpc};

pub struct Deps {
    pub store: Store,
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub cache: Cache,
    pub timing: Timing,
    pub notifier: Option<Arc<dyn Notifier>>,
}

pub fn register(app: &mut Builder, deps: Deps) -> Result<Library, StoreError> {
    let Deps {
        store,
        api,
        auth,
        player,
        settings,
        cache,
        timing,
        notifier,
    } = deps;
    let notifier = notifier.unwrap_or_else(|| Arc::new(NoopNotifier));
    let data_dir = app.config().data_dir.clone();
    let blocklist = blocked::open(&store, &data_dir)?;
    let search = open_doc(&store, search::DOC_NAME, search::DOC_VERSION, || {
        legacy::search(&data_dir)
    })?;
    let home = open_doc(&store, home::DOC_NAME, home::DOC_VERSION, || {
        legacy::home(&data_dir)
    })?;
    let releases_seen = open_doc(&store, releases::DOC_NAME, releases::DOC_VERSION, || {
        legacy::releases_seen(&data_dir)
    })?;
    let entries = blocklist.read(|list| list.entries.clone());
    let (keywords, sort_prefs) = settings.read(|settings| {
        (
            settings.blocked_keywords.clone(),
            SortPrefs {
                likes: settings.likes_sort,
                playlists: settings.playlist_sorts.clone(),
            },
        )
    });
    let inner = Inner {
        api: api.clone(),
        auth: auth.clone(),
        player,
        settings,
        cache,
        runtime: app.runtime().clone(),
        timing,
        entities: Entities::new(app),
        lists: app.family(LIST_FAMILY),
        reactions: app.family(REACTION_FAMILY),
        comment_likes: app.family(COMMENT_LIKE_FAMILY),
        moments: app.family(MOMENTS_FAMILY),
        covers: app.family(COVER_FAMILY),
        uploads: app.family(UPLOAD_FAMILY),
        upload_ids: app.slice(UPLOADS_KEY, Vec::new()),
        upload_draft: app.slice(UPLOAD_DRAFT_KEY, UploadDraft::default()),
        export: app.slice(EXPORT_KEY, None),
        export_cancel: AtomicBool::new(false),
        export_first_path: Mutex::default(),
        counts: app.slice(COUNTS_KEY, ReactionCounts::default()),
        blocked: app.slice(BLOCKED_KEY, entries),
        action_history: app.slice(
            crate::action_history::ACTION_HISTORY_KEY,
            crate::action_history::ActionHistoryState::default(),
        ),
        sync: app.slice(SYNC_KEY, SyncView::default()),
        notice: app.event(NOTICE_EVENT),
        blocklist,
        wake_sync: Arc::new(Notify::new()),
        boot_done: AtomicU64::new(0),
        generation: AtomicU64::new(0),
        likes_epoch: AtomicU64::new(0),
        all_likes: tokio::sync::Mutex::new(None),
        all_superlikes: tokio::sync::Mutex::new(None),
        all_followings: tokio::sync::Mutex::new(None),
        owned_epoch: AtomicU64::new(0),
        owned: app.slice(OWNED_KEY, Owned::default()),
        landed: Notify::new(),
        queries: Mutex::default(),
        marks: Mutex::default(),
        talk: Mutex::default(),
        orders: Mutex::default(),
        edits: Mutex::default(),
        upload_state: Mutex::default(),
        status: Mutex::default(),
        matcher: Mutex::new(Arc::new(Matcher::default())),
        held: Mutex::default(),
        me: Mutex::new(None),
        keywords: Mutex::new(keywords),
        search,
        search_state: app.slice(search::SEARCH_KEY, search::SearchState::default()),
        search_from: Mutex::default(),
        resolved: Mutex::default(),
        releases_seen,
        releases: app.event(releases::RELEASES_EVENT),
        releases_open: app.event(releases_notify::RELEASES_OPEN_EVENT),
        release_watch: Mutex::default(),
        release_notify_seq: AtomicU64::new(0),
        pending_release_toast: Mutex::default(),
        notifier,
        window: app.window().clone(),
        waves: Mutex::default(),
        taste_prefs: Mutex::default(),
        typing: Mutex::default(),
        home,
        home_state: app.slice(home::HOME_KEY, home::HomeState::default()),
        stations: Mutex::default(),
        sort_prefs: Mutex::new(sort_prefs),
        comment_deletes: Mutex::default(),
        picker: app.ports().picker.clone(),
        opener: app.ports().opener.clone(),
    };
    let library = Library(Arc::new(inner));
    let weak = library.weak();
    library.0.notifier.on_click(Arc::new(move |id: &str| {
        if let Some(inner) = weak.upgrade() {
            Library(inner).on_release_clicked(id);
        }
    }));
    library.refilter();
    library.hold_player_tracks();
    library.feed_all_likes();
    library.me_changed();
    library.release_watch_changed();
    library.publish_search();
    library.publish_home();
    library.taste_changed();
    listen::start(&library, app.store(), app.window(), &api, &auth);
    app.provide(library.clone());
    rpc::register_methods(app);
    Ok(library)
}

fn open_doc<T>(
    store: &Store,
    name: &str,
    version: u32,
    legacy: impl FnOnce() -> Option<T>,
) -> Result<sc_store::Doc<T>, StoreError>
where
    T: Serialize + serde::de::DeserializeOwned + Default + Clone + Send + Sync + 'static,
{
    let existed = store.root().join(format!("{name}.json")).exists();
    let doc = store.doc_with::<T>(name, sc_store::Migrations::new(version))?;
    if !existed && let Some(imported) = legacy() {
        doc.set(imported);
    }
    Ok(doc)
}
