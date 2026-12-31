use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_api::Api;
use sc_app::{Event, Family, FilePicker, Opener, Slice, WindowState};
use sc_auth::Auth;
use sc_cache::Cache;
use sc_i18n::Lang;
use sc_model::{Track, User};
use sc_notify::Notifier;
use sc_player::Player;
use sc_settings::{Language, SettingsHandle, TrackSort};
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::AbortHandle;

use crate::comments::CommentDeletes;
use crate::discovery::home::{HomeDoc, HomeState, Stations};
use crate::discovery::releases::{Announcement, Seen};
use crate::discovery::releases_notify::PendingReleaseToast;
use crate::discovery::search::{SearchDoc, SearchState};
use crate::discovery::session::Waves;
use crate::discovery::typing::Typing;
use crate::edits::Edits;
use crate::edits::cover::CoverChange;
use crate::entities::Entities;
use crate::export::CollectionExport;
use crate::filters::Matcher;
use crate::filters::blocked::{BlockedArtist, Blocklist};
use crate::query::Queries;
use crate::reactions::comments::CommentLike;
use crate::reactions::likes::AllLikes;
use crate::reactions::moments::Moments;
use crate::reactions::order::Orders;
use crate::reactions::owned::Walked;
use crate::reactions::talk::Talk;
use crate::reactions::{Marks, Owned, Reaction, ReactionCounts};
use crate::status::{StatusState, SyncView};
use crate::upload::{Upload, UploadDraft, Uploads};
use crate::view::ListView;

#[derive(Clone, Debug)]
pub struct Timing {
    pub gc: Duration,
    pub idle_cap: usize,
    pub sweep: Duration,
    pub recheck: Duration,
    pub sync_poll: Duration,
    pub sync_after_write: Duration,
    pub probe: Duration,
    pub probe_max: Duration,
    pub probe_budget: Duration,
    pub probe_stalled: Duration,
    pub partial_refetch: Duration,
    pub stalled_refetch: Duration,
    pub talk_ttl: Duration,
    pub create_refresh: Vec<Duration>,
    pub order_debounce: Duration,
    pub aura_debounce: Duration,
    pub cover_look: Duration,
    pub cover_look_max: Duration,
    pub cover_budget: Duration,
    pub delivery_probe: Duration,
    pub delivery_budget: Duration,
    pub vibe_poll: Duration,
    pub release_first: Duration,
    pub release_every: Duration,
    pub release_open_window: Duration,
    pub search_debounce: Duration,
    pub discover_debounce: Duration,
    pub comment_delete_undo: Duration,
    pub play_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            gc: Duration::from_secs(3 * 60),
            idle_cap: 64,
            sweep: Duration::from_secs(60),
            recheck: Duration::from_secs(5),
            sync_poll: Duration::from_secs(30),
            sync_after_write: Duration::from_secs(6),
            probe: Duration::from_secs(10),
            probe_max: Duration::from_secs(60),
            probe_budget: Duration::from_secs(15 * 60),
            probe_stalled: Duration::from_secs(5 * 60),
            partial_refetch: Duration::from_secs(30),
            stalled_refetch: Duration::from_secs(5 * 60),
            talk_ttl: Duration::from_secs(10 * 60),
            create_refresh: vec![
                Duration::from_secs(3),
                Duration::from_secs(10),
                Duration::from_secs(30),
            ],
            order_debounce: Duration::from_millis(600),
            aura_debounce: Duration::from_millis(500),
            cover_look: Duration::from_secs(4),
            cover_look_max: Duration::from_secs(60),
            cover_budget: Duration::from_secs(10 * 60),
            delivery_probe: Duration::from_secs(15),
            delivery_budget: Duration::from_secs(10 * 60),
            vibe_poll: Duration::from_millis(2500),
            release_first: Duration::from_secs(60),
            release_every: Duration::from_secs(30 * 60),
            release_open_window: Duration::from_secs(5 * 60),
            search_debounce: Duration::from_millis(350),
            discover_debounce: Duration::from_millis(220),
            comment_delete_undo: Duration::from_secs(5),
            play_wait: Duration::from_secs(20),
        }
    }
}

pub(crate) struct Inner {
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub cache: Cache,
    pub runtime: Handle,
    pub timing: Timing,
    pub entities: Entities,
    pub lists: Family<ListView>,
    pub reactions: Family<Reaction>,
    pub comment_likes: Family<CommentLike>,
    pub moments: Family<Moments>,
    pub covers: Family<CoverChange>,
    pub uploads: Family<Upload>,
    pub upload_ids: Slice<Vec<String>>,
    pub upload_draft: Slice<UploadDraft>,
    pub export: Slice<Option<CollectionExport>>,
    pub export_cancel: AtomicBool,
    pub export_first_path: Mutex<Option<(usize, PathBuf)>>,
    pub counts: Slice<ReactionCounts>,
    pub blocked: Slice<Vec<BlockedArtist>>,
    pub action_history: Slice<crate::action_history::ActionHistoryState>,
    pub sync: Slice<SyncView>,
    pub notice: Event<crate::LibraryNotice>,
    pub blocklist: Doc<Blocklist>,
    pub wake_sync: Arc<Notify>,
    pub boot_done: AtomicU64,
    pub generation: AtomicU64,
    pub likes_epoch: AtomicU64,
    pub all_likes: tokio::sync::Mutex<Option<AllLikes>>,
    pub all_superlikes: tokio::sync::Mutex<Option<Walked<Track>>>,
    pub all_followings: tokio::sync::Mutex<Option<Walked<User>>>,
    pub owned_epoch: AtomicU64,
    pub owned: Slice<Owned>,
    pub landed: Notify,
    pub queries: Mutex<Queries>,
    pub marks: Mutex<Marks>,
    pub talk: Mutex<Talk>,
    pub orders: Mutex<Orders>,
    pub edits: Mutex<Edits>,
    pub upload_state: Mutex<Uploads>,
    pub status: Mutex<StatusState>,
    pub matcher: Mutex<Arc<Matcher>>,
    pub held: Mutex<HashMap<String, Arc<Track>>>,
    pub me: Mutex<Option<String>>,
    pub keywords: Mutex<Vec<String>>,
    pub search: Doc<SearchDoc>,
    pub search_state: Slice<SearchState>,
    pub search_from: Mutex<Option<String>>,
    pub resolved: Mutex<crate::discovery::resolved::ResolvedCache>,
    pub releases_seen: Doc<Seen>,
    pub releases: Event<Announcement>,
    pub releases_open: Event<()>,
    pub release_watch: Mutex<Option<AbortHandle>>,
    pub release_notify_seq: AtomicU64,
    pub pending_release_toast: Mutex<Option<PendingReleaseToast>>,
    pub notifier: Arc<dyn Notifier>,
    pub window: Slice<WindowState>,
    pub waves: Mutex<Waves>,
    pub taste_prefs: Mutex<Option<TastePrefs>>,
    pub typing: Mutex<Typing>,
    pub home: Doc<HomeDoc>,
    pub home_state: Slice<HomeState>,
    pub stations: Mutex<Stations>,
    pub sort_prefs: Mutex<SortPrefs>,
    pub comment_deletes: Mutex<CommentDeletes>,
    pub picker: Arc<dyn FilePicker>,
    pub opener: Arc<dyn Opener>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SortPrefs {
    pub likes: TrackSort,
    pub playlists: BTreeMap<String, TrackSort>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TastePrefs {
    pub languages: Vec<String>,
    pub genres: Vec<String>,
    pub hide_listened: bool,
    pub hide_liked: bool,
    pub no_remixes: bool,
    pub discovery: i32,
    pub popularity: i32,
    pub versions: String,
    pub anchor: String,
    pub seed_tracks: Vec<String>,
    pub seed_artists: Vec<String>,
    pub vibe: String,
    pub energy: i32,
    pub mood: i32,
    pub focus: i32,
    pub source_balance: i32,
    pub era: String,
    pub duration: String,
    pub vocals: String,
    pub exclude_genres: Vec<String>,
    pub exclude_languages: Vec<String>,
    pub avoid_tracks: Vec<String>,
    pub avoid_artists: Vec<String>,
    pub cluster: Option<u8>,
}

impl TastePrefs {
    pub(crate) fn from_settings(settings: &sc_settings::Settings) -> Self {
        Self {
            languages: settings.soundwave_languages.clone(),
            genres: settings.soundwave_genres.clone(),
            hide_listened: settings.soundwave_hide_listened,
            hide_liked: settings.soundwave_hide_liked,
            no_remixes: settings.soundwave_no_remixes,
            discovery: (settings.soundwave_discovery * 100.0).round() as i32,
            popularity: (settings.soundwave_popularity * 100.0).round() as i32,
            versions: settings.soundwave_versions.clone(),
            anchor: settings.soundwave_anchor.clone(),
            seed_tracks: settings
                .soundwave_seed_tracks
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            seed_artists: settings
                .soundwave_seed_artists
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            vibe: settings.soundwave_vibe.clone(),
            energy: (settings.soundwave_energy * 100.0).round() as i32,
            mood: (settings.soundwave_mood * 100.0).round() as i32,
            focus: (settings.soundwave_focus * 100.0).round() as i32,
            source_balance: (settings.soundwave_source_balance * 100.0).round() as i32,
            era: settings.soundwave_era.clone(),
            duration: settings.soundwave_duration.clone(),
            vocals: settings.soundwave_vocals.clone(),
            exclude_genres: settings.soundwave_exclude_genres.clone(),
            exclude_languages: settings.soundwave_exclude_languages.clone(),
            avoid_tracks: settings
                .soundwave_avoid_tracks
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            avoid_artists: settings
                .soundwave_avoid_artists
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            cluster: settings.soundwave_cluster,
        }
    }
}

#[derive(Clone)]
pub struct Library(pub(crate) Arc<Inner>);

impl Library {
    pub fn boot_count(&self) -> u64 {
        self.0.boot_done.load(Ordering::SeqCst)
    }

    pub(crate) fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::SeqCst)
    }

    pub(crate) fn next_generation(&self) -> u64 {
        self.0.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub(crate) fn me(&self) -> Option<String> {
        lock(&self.0.me).clone()
    }

    pub(crate) fn queries(&self) -> MutexGuard<'_, Queries> {
        lock(&self.0.queries)
    }

    pub(crate) fn marks(&self) -> MutexGuard<'_, Marks> {
        lock(&self.0.marks)
    }

    pub(crate) fn talk(&self) -> MutexGuard<'_, Talk> {
        lock(&self.0.talk)
    }

    pub(crate) fn orders(&self) -> MutexGuard<'_, Orders> {
        lock(&self.0.orders)
    }

    pub(crate) fn edits(&self) -> MutexGuard<'_, Edits> {
        lock(&self.0.edits)
    }

    pub(crate) fn uploads(&self) -> MutexGuard<'_, Uploads> {
        lock(&self.0.upload_state)
    }

    pub(crate) fn status(&self) -> MutexGuard<'_, StatusState> {
        lock(&self.0.status)
    }

    pub(crate) fn held(&self) -> MutexGuard<'_, HashMap<String, Arc<Track>>> {
        lock(&self.0.held)
    }

    pub(crate) fn weak(&self) -> std::sync::Weak<Inner> {
        Arc::downgrade(&self.0)
    }

    pub(crate) fn sort_for(&self, key: &crate::keys::ListKey) -> TrackSort {
        match key {
            crate::keys::ListKey::Likes => self.0.settings.read(|settings| settings.likes_sort),
            crate::keys::ListKey::PlaylistTracks { urn } => self.0.settings.read(|settings| {
                settings
                    .playlist_sorts
                    .get(urn)
                    .copied()
                    .unwrap_or(TrackSort::Default)
            }),
            _ => TrackSort::Default,
        }
    }

    pub(crate) fn lang(&self) -> Lang {
        match self.0.settings.read(|settings| settings.language) {
            Language::En => Lang::En,
            Language::Ru => Lang::Ru,
            Language::Tr => Lang::Tr,
            Language::Ko => Lang::Ko,
            Language::Pt => Lang::Pt,
            Language::Es => Lang::Es,
            Language::Fr => Lang::Fr,
            Language::Uk => Lang::Uk,
            Language::De => Lang::De,
            Language::Ar => Lang::Ar,
            Language::Zh => Lang::Zh,
        }
    }

    pub fn invalidate_playlists(&self, urns: &[String]) {
        self.invalidate(|key| match key {
            crate::keys::ListKey::MyPlaylists => true,
            crate::keys::ListKey::Playlist { urn }
            | crate::keys::ListKey::PlaylistHead { urn }
            | crate::keys::ListKey::PlaylistTracks { urn } => {
                urns.iter().any(|target| target == urn)
            }
            _ => false,
        });
        self.note_write("/playlists");
    }

    pub fn invalidate_likes(&self) {
        self.drop_all_likes();
        self.invalidate(|key| *key == crate::keys::ListKey::Likes);
    }

    pub fn remember_tracks(&self, tracks: &[Track]) {
        for track in tracks {
            self.0.entities.put_track(track);
        }
    }

    pub fn sync_view(&self) -> SyncView {
        self.0.sync.get()
    }

    pub(crate) fn later(
        &self,
        wait: Duration,
        then: impl FnOnce(Library) + Send + 'static,
    ) -> AbortHandle {
        let weak = self.weak();
        let generation = self.generation();
        let task = self.0.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(inner) = weak.upgrade() {
                let library = Library(inner);
                if library.generation() == generation {
                    then(library);
                }
            }
        });
        task.abort_handle()
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
