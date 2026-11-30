mod args;
mod collection;
mod entities;
mod fetch;
mod filters;
mod items;
mod keys;
mod legacy;
mod library;
mod listen;
mod merge;
mod play;
mod player;
mod query;
mod reactions;
mod rpc;
mod status;
mod view;
mod wait;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_cache::Cache;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Store};
use serde::Serialize;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::entities::Entities;
use crate::filters::Matcher;
use crate::library::Inner;

pub use args::{
    LibraryBlock, LibraryCommentLikes, LibraryLikeComment, LibraryList, LibraryMoments,
    LibraryMoveSuperlike, LibraryOrder, LibraryOrderReset, LibraryPlay, LibraryReact,
    LibrarySyncRetry, LibraryToggle, LibraryUnblock, LibraryUndoDislike, LibraryUrn,
};
pub use entities::{HISTORY_FAMILY, PLAYLIST_FAMILY, TRACK_FAMILY, USER_EXTRA_FAMILY, USER_FAMILY};
pub use filters::blocked::{BLOCKED_KEY, BlockKind, BlockedArtist};
pub use items::{HistoryEntry, UserExtra};
pub use keys::{ItemKind, LIST_FAMILY, ListKey};
pub use library::{Library, Timing};
pub use reactions::comments::{COMMENT_LIKE_FAMILY, CommentLike};
pub use reactions::moments::{
    MOMENTS_FAMILY, Moment, Moments, ReactionValue, ValueCount, emoji_of,
};
pub use reactions::order::{OrderList, OrderTarget};
pub use reactions::{
    COUNTS_KEY, DislikeUndo, LikedTracks, REACTION_FAMILY, Reaction, ReactionCounts, SuperlikeQuota,
};
pub use status::{
    CreateState, PlaylistCreate, SYNC_KEY, SyncPhase, SyncStatus, SyncView, phase_of,
};
pub use view::{
    CollectionInfo, CollectionState, ListError, ListView, SyncWait, WaitKind, WaitLane,
};

pub const NOTICE_EVENT: &str = "library.notice";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LibraryNotice {
    SuperlikeLimit { urn: String },
    LinkNeeded { relink: bool },
    OrderFailed { list: OrderList, changed: bool },
    SyncRetryFailed,
}

pub struct Deps {
    pub store: Store,
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub cache: Cache,
    pub timing: Timing,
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
    } = deps;
    let blocklist = filters::blocked::open(&store, &app.config().data_dir)?;
    let entries = blocklist.read(|list| list.entries.clone());
    let keywords = settings.read(|settings| settings.blocked_keywords.clone());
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
        counts: app.slice(COUNTS_KEY, ReactionCounts::default()),
        blocked: app.slice(BLOCKED_KEY, entries),
        sync: app.slice(SYNC_KEY, SyncView::default()),
        notice: app.event(NOTICE_EVENT),
        blocklist,
        wake_sync: Arc::new(Notify::new()),
        generation: AtomicU64::new(0),
        likes_epoch: AtomicU64::new(0),
        all_likes: tokio::sync::Mutex::new(None),
        queries: Mutex::default(),
        marks: Mutex::default(),
        talk: Mutex::default(),
        orders: Mutex::default(),
        status: Mutex::default(),
        matcher: Mutex::new(Arc::new(Matcher::default())),
        held: Mutex::default(),
        me: Mutex::new(None),
        keywords: Mutex::new(keywords),
    };
    let library = Library(Arc::new(inner));
    library.refilter();
    library.hold_player_tracks();
    library.feed_all_likes();
    library.me_changed();
    listen::start(&library, app.store(), &api, &auth);
    app.provide(library.clone());
    rpc::register_methods(app);
    Ok(library)
}
