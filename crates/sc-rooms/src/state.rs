use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sc_app::{Event, Slice, Store};
use sc_auth::Auth;
use sc_chat::ConvId;
use sc_chat_app::Chat;
use sc_player::{DECK_KEY, Player, PlayerDeck, SavedQueue};
use sc_settings::SettingsHandle;
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};
use tokio::task::AbortHandle;

use crate::api::RoomsApi;
use crate::clock::{ClockCalibrator, WallClock};
use crate::text::{lang_of, notice};
use crate::timing::Timing;
use crate::types::{
    RoomChatState, RoomError, RoomNotice, RoomNoticeKind, RoomOpenList, RoomPhase, RoomRole,
    RoomState, RoomSuggestion, RoomSync, RoomSyncStats, RoomSyncStatus,
};
use crate::view::{build_state, build_sync, build_sync_stats};
use crate::wire::WireRoomView;

pub(crate) struct Slices {
    pub state: Slice<RoomState>,
    pub sync: Slice<RoomSync>,
    pub open: Slice<RoomOpenList>,
    pub chat: Slice<RoomChatState>,
    pub notice: Event<RoomNotice>,
}

pub(crate) struct SessionData {
    pub generation: u64,
    pub phase: RoomPhase,
    pub room: Option<WireRoomView>,
    pub self_id: Option<String>,
    pub session_token: Option<String>,
    pub open_token: Option<String>,
    pub open_generation: u64,
    pub role: Option<RoomRole>,
    pub sync_status: RoomSyncStatus,
    pub waiting_for: usize,
    pub drift_ms: i64,
    pub nudging: bool,
    pub clock: ClockCalibrator,
    pub suggestions: Vec<RoomSuggestion>,
    pub auto_queued: HashSet<String>,
    pub error: Option<RoomError>,
    pub open: RoomOpenList,
    pub chat: RoomChatState,
    pub synced_room_conv: Option<ConvId>,
    pub chat_failures: u32,
    pub last_chat_ready: bool,
    pub saved_queue: Option<SavedQueue>,
    pub poll_task: Option<AbortHandle>,
    pub warm_task: Option<AbortHandle>,
    pub role_tasks: Vec<AbortHandle>,
    pub watcher_tasks: Vec<AbortHandle>,
    pub open_task: Option<AbortHandle>,
    pub chat_retry_task: Option<AbortHandle>,
    pub handoff_task: Option<AbortHandle>,
    pub expiry_task: Option<AbortHandle>,
    pub host_wake: Option<Arc<Notify>>,
    pub guest_wake: Option<Arc<Notify>>,
}

impl Default for SessionData {
    fn default() -> Self {
        Self {
            generation: 0,
            phase: RoomPhase::Idle,
            room: None,
            self_id: None,
            session_token: None,
            open_token: None,
            open_generation: 0,
            role: None,
            sync_status: RoomSyncStatus::Synced,
            waiting_for: 0,
            drift_ms: 0,
            nudging: false,
            clock: ClockCalibrator::default(),
            suggestions: Vec::new(),
            auto_queued: HashSet::new(),
            error: None,
            open: RoomOpenList::default(),
            chat: RoomChatState::default(),
            synced_room_conv: None,
            chat_failures: 0,
            last_chat_ready: false,
            saved_queue: None,
            poll_task: None,
            warm_task: None,
            role_tasks: Vec::new(),
            watcher_tasks: Vec::new(),
            open_task: None,
            chat_retry_task: None,
            handoff_task: None,
            expiry_task: None,
            host_wake: None,
            guest_wake: None,
        }
    }
}

pub(crate) struct Inner {
    pub api: RoomsApi,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub chat: Option<Chat>,
    pub app_store: Store,
    pub runtime: Handle,
    pub clock: WallClock,
    pub timing: Timing,
    pub slices: Slices,
    pub data: Mutex<SessionData>,
    pub room_notify: Arc<Notify>,
    pub view_tx: watch::Sender<Option<WireRoomView>>,
    pub publish_lock: Arc<tokio::sync::Mutex<()>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut data) = self.data.lock() {
            stop_task(&mut data.poll_task);
            stop_task(&mut data.warm_task);
            stop_task(&mut data.open_task);
            stop_task(&mut data.chat_retry_task);
            stop_task(&mut data.handoff_task);
            stop_task(&mut data.expiry_task);
            for task in data.role_tasks.drain(..) {
                task.abort();
            }
            for task in data.watcher_tasks.drain(..) {
                task.abort();
            }
            if let Some(wake) = data.host_wake.take() {
                wake.notify_waiters();
            }
            if let Some(wake) = data.guest_wake.take() {
                wake.notify_waiters();
            }
            if let Some(conv) = data.synced_room_conv.take()
                && let Some(chat) = &self.chat
            {
                chat.clear_room(conv);
            }
        }
        self.player.set_director(None);
        self.player.set_start_gate(None);
        self.player.set_room_crossfade(false);
        self.player.set_rate_nudge(1.0);
    }
}

#[derive(Clone)]
pub struct Rooms(pub(crate) Arc<Inner>);

#[derive(Clone)]
pub struct RoomsWeak(pub(crate) Weak<Inner>);

impl RoomsWeak {
    pub fn upgrade(&self) -> Option<Rooms> {
        self.0.upgrade().map(Rooms)
    }
}

impl Rooms {
    pub fn downgrade(&self) -> RoomsWeak {
        RoomsWeak(Arc::downgrade(&self.0))
    }

    pub fn sync_stats(&self) -> RoomSyncStats {
        build_sync_stats(&self.data())
    }

    pub(crate) fn data(&self) -> MutexGuard<'_, SessionData> {
        self.0.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn current_token(&self) -> Option<String> {
        self.0.auth.token().borrow().clone()
    }

    pub(crate) fn server_time_ms(&self) -> f64 {
        let local = self.0.clock.now_ms();
        self.data().clock.server_time(local)
    }

    pub(crate) fn one_way_ms(&self) -> f64 {
        self.data().clock.one_way_delay()
    }

    pub(crate) fn lang(&self) -> sc_i18n::Lang {
        lang_of(self.0.settings.read(|settings| settings.language))
    }

    pub(crate) fn emit_notice(&self, kind: RoomNoticeKind) {
        let item = notice(self.lang(), kind);
        self.0.slices.notice.emit(&item);
    }

    pub(crate) fn deck_state(&self) -> PlayerDeck {
        self.0
            .app_store
            .get(DECK_KEY)
            .and_then(|slice| PlayerDeck::deserialize(&*slice.value).ok())
            .unwrap_or_default()
    }

    pub(crate) fn is_track_loaded(&self) -> bool {
        let deck = self.deck_state();
        deck.file.is_some() && !deck.loading && self.0.player.current().is_some()
    }

    pub(crate) fn track_duration(&self) -> Option<f64> {
        let deck = self.deck_state();
        deck.duration.filter(|d| *d > 0.0).or_else(|| {
            self.0
                .player
                .current()
                .map(|track| f64::from(track.duration) / 1000.0)
                .filter(|d| *d > 0.0)
        })
    }

    pub(crate) fn publish_all(&self) {
        let (state_view, sync_view, chat_view) = {
            let data = self.data();
            let now = data.clock.server_time(self.0.clock.now_ms()).round() as i64;
            let state_view = build_state(&data, now);
            let sync_view = build_sync(&data);
            let chat_view = data.chat.clone();
            (state_view, sync_view, chat_view)
        };
        if self.0.slices.state.read(|known| *known != state_view) {
            self.0.slices.state.set(state_view);
        }
        if self.0.slices.sync.read(|known| *known != sync_view) {
            self.0.slices.sync.set(sync_view);
        }
        if self.0.slices.chat.read(|known| *known != chat_view) {
            self.0.slices.chat.set(chat_view);
        }
        self.sync_chat_room();
    }

    pub(crate) fn publish_sync_only(&self) {
        let sync_view = build_sync(&self.data());
        if self.0.slices.sync.read(|known| *known != sync_view) {
            self.0.slices.sync.set(sync_view);
        }
    }

    pub(crate) fn publish_open(&self) {
        let open = self.data().open.clone();
        if self.0.slices.open.read(|known| *known != open) {
            self.0.slices.open.set(open);
        }
    }

    pub(crate) fn publish_chat(&self) {
        let chat = self.data().chat.clone();
        if self.0.slices.chat.read(|known| *known != chat) {
            self.0.slices.chat.set(chat);
        }
        self.sync_chat_room();
    }
}

pub(crate) fn stop_task(handle: &mut Option<AbortHandle>) {
    if let Some(task) = handle.take() {
        task.abort();
    }
}
