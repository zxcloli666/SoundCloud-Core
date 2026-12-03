mod args;
mod collection;
mod comments;
mod discovery;
mod edits;
mod enqueue;
mod entities;
mod export;
mod fetch;
mod filters;
mod items;
mod keys;
mod kinds;
mod legacy;
mod library;
mod listen;
mod merge;
mod pages;
mod plans;
mod play;
mod player;
mod query;
mod reactions;
mod rpc;
mod sort;
mod status;
mod upload;
mod view;
mod wait;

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
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use ts_rs::TS;

use crate::discovery::{home, releases, search};
use crate::entities::Entities;
use crate::filters::Matcher;
use crate::library::{Inner, SortPrefs};

pub use args::{
    LibraryBlock, LibraryCommentDelete, LibraryCommentLikes, LibraryCommentUndo, LibraryFilter,
    LibraryGenreAura, LibraryLikeComment, LibraryList, LibraryMoments, LibraryMoveSuperlike,
    LibraryOrder, LibraryOrderReset, LibraryPlay, LibraryPlayCluster, LibraryPlaylistArrange,
    LibraryPlaylistMove, LibraryRandom, LibraryReact, LibraryResolve, LibrarySearchFrom,
    LibrarySearchPrefs, LibrarySearchQuery, LibraryStation, LibrarySyncRetry, LibraryToggle,
    LibraryType, LibraryUnblock, LibraryUndoDislike, LibraryUrn,
};
pub use discovery::filter::*;
pub use discovery::genre::{
    GENRES, GenreAura, GenreChip, GenreShare, genre_color, genre_energy, top_genres, vibe_energy,
};
pub use discovery::home::{HOME_KEY, HomeState};
pub use discovery::link::*;
pub use discovery::play::RandomKind;
pub use discovery::releases::{Announcement, RELEASES_EVENT};
pub use discovery::releases_notify::RELEASES_OPEN_EVENT;
pub use discovery::search::{SEARCH_KEY, SearchLayout, SearchPrefs, SearchState, SearchView};
pub use discovery::session::ClusterFeedback;
pub use discovery::typing::{SearchBox, Typed};
pub use edits::cover::{COVER_FAMILY, CoverChange, CoverPhase, CoverProblem};
pub use edits::duplicates::{DuplicateCopy, DuplicateGroup, find_duplicates};
pub use edits::pick::{pick_by_title, search_key};
pub use edits::rating::{RatingQuality, RatingTier, TrackRating, rating_of};
pub use edits::tags::{format_tags, parse_tags, split_tags};
pub use edits::{Created, PlaylistPlace, TrackDetails, Visibility};
pub use entities::{
    CATALOG_ALBUM_FAMILY, CATALOG_ARTIST_FAMILY, COMMENT_FAMILY, HISTORY_FAMILY, PLAYLIST_FAMILY,
    RATING_FAMILY, TRACK_FAMILY, TrackEntity, USER_EXTRA_FAMILY, USER_FAMILY,
};
pub use export::names::{numbered_file_names, sanitize_filename};
pub use export::{CollectionExport, EXPORT_KEY, ExportStatus, SaveNames};
pub use filters::blocked::{BLOCKED_KEY, BlockKind, BlockedArtist};
pub use items::{HistoryEntry, UserExtra};
pub use keys::{ArtistRole, ItemKind, LIST_FAMILY, ListKey, MIN_QUERY, StatsPeriod, TracksSort};
pub use kinds::{AlbumKind, AlbumSort, ArtistSort, SearchMode, SearchSource, StripKind};
pub use library::{Library, Timing};
pub use pages::{
    Album, AlbumArtist, Artist, ArtistAlbum, ArtistScAccount, ArtistSocial, ArtistStar, Aura,
    AuraPalette, CatalogAlbum, CatalogAlbumArtist, CatalogArtist, CatalogTag, Cluster, ClusterId,
    ClusterNeighbor, DiscoverSummary, GenreShelf, ListenerKind, PageData, RelatedArtist, Rhythm,
    SpotlightItem, Stats, StatsDelta, StatsTotals, StatsUnit, TimelineBar, TopArtist, TopTrack,
    WaveTrouble, YearBucket, aura_presets, resolve_aura,
};
pub use reactions::comments::{COMMENT_LIKE_FAMILY, CommentLike};
pub use reactions::moments::{
    MOMENTS_FAMILY, Moment, Moments, ReactionValue, ValueCount, emoji_of,
};
pub use reactions::order::{OrderList, OrderTarget};
pub use reactions::{
    COUNTS_KEY, DislikeUndo, LikedTracks, OWNED_KEY, Owned, REACTION_FAMILY, Reaction,
    ReactionCounts, SuperlikeQuota,
};
pub use sort::LibraryArrangeMode;
pub use status::{
    CreateState, PlaylistCreate, SYNC_KEY, SyncPhase, SyncStatus, SyncView, phase_of,
};
pub use upload::{
    ARTWORK_EXTENSIONS, AUDIO_EXTENSIONS, UPLOAD_DRAFT_KEY, UPLOAD_FAMILY, UPLOADS_KEY, Upload,
    UploadAction, UploadDraft, UploadFields, UploadPhase, UploadProblem, UploadRequest,
    title_from_file,
};
pub use view::{
    CollectionInfo, CollectionState, Delivery, ListError, ListView, SyncWait, Trouble, WaitKind,
    WaitLane,
};

pub const NOTICE_EVENT: &str = "library.notice";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LibraryNotice {
    SuperlikeLimit {
        urn: String,
    },
    LinkNeeded {
        relink: bool,
    },
    OrderFailed {
        list: OrderList,
        changed: bool,
    },
    SyncRetryFailed,
    PlaylistRenamed {
        urn: String,
        title: String,
    },
    PlaylistDeleted {
        urn: String,
    },
    PlaylistArranged {
        urn: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
    },
    PlaylistDupesRemoved {
        urn: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
    },
    CommentDeleted {
        track: String,
        comment: String,
        message: String,
        #[serde(rename = "undoLabel")]
        #[ts(rename = "undoLabel")]
        undo_label: String,
        #[serde(rename = "durationMs")]
        #[ts(rename = "durationMs")]
        duration_ms: u32,
    },
    ReleasesReady {
        body: String,
        #[serde(rename = "openLabel")]
        #[ts(rename = "openLabel")]
        open_label: String,
    },
}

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
    let blocklist = filters::blocked::open(&store, &data_dir)?;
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
        counts: app.slice(COUNTS_KEY, ReactionCounts::default()),
        blocked: app.slice(BLOCKED_KEY, entries),
        sync: app.slice(SYNC_KEY, SyncView::default()),
        notice: app.event(NOTICE_EVENT),
        blocklist,
        wake_sync: Arc::new(Notify::new()),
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
        releases_open: app.event(RELEASES_OPEN_EVENT),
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
