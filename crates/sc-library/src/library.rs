use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_api::Api;
use sc_app::{Event, Family, Slice};
use sc_auth::Auth;
use sc_model::Track;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast};
use tokio::task::AbortHandle;

use crate::entities::Entities;
use crate::filters::Matcher;
use crate::filters::blocked::{BlockedArtist, Blocklist};
use crate::query::Queries;
use crate::reactions::comments::CommentLike;
use crate::reactions::likes::AllLikes;
use crate::reactions::moments::Moments;
use crate::reactions::order::Orders;
use crate::reactions::talk::Talk;
use crate::reactions::{LikedChange, Marks, Reaction, ReactionCounts};
use crate::status::{StatusState, SyncView};
use crate::view::ListView;

pub(crate) const CHANGES: usize = 256;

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
        }
    }
}

pub(crate) struct Inner {
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub runtime: Handle,
    pub timing: Timing,
    pub entities: Entities,
    pub lists: Family<ListView>,
    pub reactions: Family<Reaction>,
    pub comment_likes: Family<CommentLike>,
    pub moments: Family<Moments>,
    pub counts: Slice<ReactionCounts>,
    pub blocked: Slice<Vec<BlockedArtist>>,
    pub sync: Slice<SyncView>,
    pub notice: Event<crate::LibraryNotice>,
    pub blocklist: Doc<Blocklist>,
    pub changes: broadcast::Sender<LikedChange>,
    pub wake_sync: Arc<Notify>,
    pub generation: AtomicU64,
    pub likes_epoch: AtomicU64,
    pub all_likes: tokio::sync::Mutex<Option<AllLikes>>,
    pub queries: Mutex<Queries>,
    pub marks: Mutex<Marks>,
    pub talk: Mutex<Talk>,
    pub orders: Mutex<Orders>,
    pub status: Mutex<StatusState>,
    pub matcher: Mutex<Arc<Matcher>>,
    pub held: Mutex<HashMap<String, Arc<Track>>>,
    pub me: Mutex<Option<String>>,
    pub keywords: Mutex<Vec<String>>,
}

#[derive(Clone)]
pub struct Library(pub(crate) Arc<Inner>);

impl Library {
    pub fn subscribe(&self) -> broadcast::Receiver<LikedChange> {
        self.0.changes.subscribe()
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

    pub(crate) fn status(&self) -> MutexGuard<'_, StatusState> {
        lock(&self.0.status)
    }

    pub(crate) fn held(&self) -> MutexGuard<'_, HashMap<String, Arc<Track>>> {
        lock(&self.0.held)
    }

    pub(crate) fn tell(&self, change: LikedChange) {
        let _ = self.0.changes.send(change);
    }

    pub(crate) fn weak(&self) -> std::sync::Weak<Inner> {
        Arc::downgrade(&self.0)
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
