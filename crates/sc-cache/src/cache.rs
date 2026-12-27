use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};

use sc_api::Api;
use sc_app::{Event, Family, Slice};
use sc_net::Net;
use tokio::sync::{Mutex as AsyncMutex, Notify, OnceCell, Semaphore, broadcast, watch};
use tokio::task::AbortHandle;

use crate::background::BackgroundQueue;
use crate::bases::Bases;
use crate::fsops;
use crate::meta::PlaybackQuality;
use crate::offline::Offline;
use crate::ports::{Decryptor, Transcoder};
use crate::prefs::Prefs;
use crate::reel::open::LiveSlot;
use crate::refusal::Refusal;
use crate::roots::Roots;
use crate::sources::anon::Anon;
use crate::storage::StorageCooldown;
use crate::types::{BulkProgress, BulkStatus, BulkView, DownloadProgress, Saved, TranscodeStatus};

const MAX_PARALLEL_PRELOADS: usize = 20;
const MAX_PARALLEL_BULK: usize = 4;
const MAX_PARALLEL_BACKGROUND_HQ: usize = 1;
const MAX_PARALLEL_TRANSCODES: usize = 2;
const EVENT_CAPACITY: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheEvent {
    RequestFailed {
        service: String,
        path: String,
        class: String,
        message: String,
        trace: String,
    },
}

pub(crate) struct ActiveDownload {
    pub notify: Arc<Notify>,
    pub result: Arc<AsyncMutex<Option<Result<PathBuf, String>>>>,
    pub playback_joined: Arc<Notify>,
}

pub(crate) struct Parts {
    pub roots: Roots,
    pub net: Net,
    pub api: Api,
    pub bases: Bases,
    pub transcoder: Option<Arc<dyn Transcoder>>,
    pub decryptor: Option<Arc<dyn Decryptor>>,
    pub prefs: watch::Receiver<Prefs>,
    pub playing: watch::Receiver<Option<String>>,
    pub saved: Slice<Saved>,
    pub forge: Slice<TranscodeStatus>,
    pub downloads: Family<DownloadProgress>,
    pub bulk_view: Slice<BulkView>,
    pub bulk_finished: Event<BulkProgress>,
    pub offline: Offline,
}

pub struct Inner {
    pub(crate) roots: Roots,
    pub(crate) net: Net,
    pub(crate) api: Api,
    pub(crate) bases: Bases,
    pub(crate) transcoder: Option<Arc<dyn Transcoder>>,
    pub(crate) decryptor: Option<Arc<dyn Decryptor>>,
    pub(crate) prefs: watch::Receiver<Prefs>,
    pub(crate) playing: watch::Receiver<Option<String>>,
    pub(crate) saved: Slice<Saved>,
    pub(crate) forge: Slice<TranscodeStatus>,
    pub(crate) downloads: Family<DownloadProgress>,
    pub(crate) bulk_view: Slice<BulkView>,
    pub(crate) bulk_finished: Event<BulkProgress>,
    pub(crate) offline: Offline,
    pub(crate) anon: Anon,
    pub(crate) active: AsyncMutex<HashMap<String, ActiveDownload>>,
    pub(crate) live: AsyncMutex<HashMap<String, LiveSlot>>,
    pub(crate) preload_slots: Arc<Semaphore>,
    pub(crate) bulk_slots: Arc<Semaphore>,
    pub(crate) background_hq: Arc<Semaphore>,
    pub(crate) background_queue: BackgroundQueue,
    pub(crate) transcode_slots: Semaphore,
    pub(crate) transcoding: Mutex<HashSet<String>>,
    pub(crate) probing: Mutex<HashSet<PathBuf>>,
    pub(crate) exporting: Mutex<HashMap<String, u32>>,
    pub(crate) truncated: Mutex<HashMap<String, u8>>,
    pub(crate) bulk_status: Mutex<Option<BulkStatus>>,
    pub(crate) bulk_cancel: AtomicBool,
    pub(crate) mp3_encoder: OnceCell<bool>,
    pub(crate) storage_cooldowns: Mutex<HashMap<String, StorageCooldown>>,
    pub(crate) upgrades: Mutex<HashSet<String>>,
    pub(crate) refusal: Mutex<Option<Refusal>>,
    pub(crate) preloads: Arc<Mutex<Vec<AbortHandle>>>,
    events: broadcast::Sender<CacheEvent>,
}

#[derive(Clone)]
pub struct Cache(Arc<Inner>);

#[derive(Clone)]
pub struct CacheWeak(Weak<Inner>);

impl CacheWeak {
    pub fn upgrade(&self) -> Option<Cache> {
        self.0.upgrade().map(Cache)
    }
}

impl From<Cache> for CacheWeak {
    fn from(cache: Cache) -> Self {
        cache.downgrade()
    }
}

impl Deref for Cache {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl Cache {
    pub(crate) fn new(parts: Parts) -> Self {
        for dir in [
            &parts.roots.incoming,
            &parts.roots.audio,
            &parts.roots.liked,
        ] {
            fsops::sweep_temp_files(dir);
            fsops::rename_legacy_files(dir);
        }
        let anon = Anon::new(parts.net.clone());
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        Self(Arc::new(Inner {
            roots: parts.roots,
            net: parts.net,
            api: parts.api,
            bases: parts.bases,
            transcoder: parts.transcoder,
            decryptor: parts.decryptor,
            prefs: parts.prefs,
            playing: parts.playing,
            saved: parts.saved,
            forge: parts.forge,
            downloads: parts.downloads,
            bulk_view: parts.bulk_view,
            bulk_finished: parts.bulk_finished,
            offline: parts.offline,
            anon,
            active: AsyncMutex::default(),
            live: AsyncMutex::default(),
            preload_slots: Arc::new(Semaphore::new(MAX_PARALLEL_PRELOADS)),
            bulk_slots: Arc::new(Semaphore::new(MAX_PARALLEL_BULK)),
            background_hq: Arc::new(Semaphore::new(MAX_PARALLEL_BACKGROUND_HQ)),
            background_queue: BackgroundQueue::default(),
            transcode_slots: Semaphore::new(MAX_PARALLEL_TRANSCODES),
            transcoding: Mutex::default(),
            probing: Mutex::default(),
            exporting: Mutex::default(),
            truncated: Mutex::default(),
            bulk_status: Mutex::default(),
            bulk_cancel: AtomicBool::new(false),
            mp3_encoder: OnceCell::new(),
            storage_cooldowns: Mutex::default(),
            upgrades: Mutex::default(),
            refusal: Mutex::default(),
            preloads: Arc::new(Mutex::new(Vec::new())),
            events,
        }))
    }

    pub fn downgrade(&self) -> CacheWeak {
        CacheWeak(Arc::downgrade(&self.0))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CacheEvent> {
        self.events.subscribe()
    }

    pub(crate) fn emit(&self, event: CacheEvent) {
        let _ = self.events.send(event);
    }

    pub(crate) fn session_token(&self) -> Option<String> {
        self.api.session().map(|session| session.token)
    }

    pub(crate) fn premium(&self) -> bool {
        self.api.session().is_some_and(|session| session.premium)
    }

    pub fn requested_quality(&self) -> PlaybackQuality {
        self.prefs.borrow().requested_quality(self.premium())
    }
}

impl Cache {
    pub(crate) fn try_acquire_preload_slot(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.preload_slots.clone().try_acquire_owned().ok()
    }
}
