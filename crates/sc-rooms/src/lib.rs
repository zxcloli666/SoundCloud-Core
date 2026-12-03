mod accept;
mod api;
mod args;
mod changes;
mod chat_actions;
mod chat_glue;
pub mod chat_state;
#[cfg(test)]
mod chat_tests;
pub mod clock;
pub mod drift;
mod guest;
mod guest_sync;
mod host;
mod host_gate;
mod host_publish;
mod lifecycle;
mod links;
mod poll;
mod rpc;
mod rpc_settings;
pub mod rules;
mod session;
mod state;
pub mod text;
mod timing;
mod types;
mod view;
mod view_types;
pub mod wire;

use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_chat_app::Chat;
use sc_player::Player;
use sc_settings::SettingsHandle;
use tokio::sync::{Notify, watch};

use crate::api::RoomsApi;
use crate::clock::WallClock;
use crate::state::{Inner, SessionData, Slices};

pub use args::{
    RoomBackdropArgs, RoomBackdropReportArg, RoomBackdropStoredArg, RoomBoolArgs, RoomCodeArgs,
    RoomCoverArgs, RoomCreateArgs, RoomCrossfadeArgs, RoomImagesArgs, RoomJoinArgs,
    RoomJoinOpenArgs, RoomLinkCheckArgs, RoomMemberArgs, RoomModeratorArgs, RoomMuteArgs,
    RoomQueueArgs, RoomSlowModeArgs, RoomSuggestArgs, RoomTitleArgs, RoomVisibilityArgs,
    RoomWatchArgs,
};
pub use clock::{ClockCalibrator, ClockSample, SAMPLE_LIMIT, clock_sample, position_at};
pub use drift::{
    DRIFT_BADGE_SEC, DRIFT_DEADBAND_SEC, DRIFT_SEEK_SEC, DRIFT_SETTLED_SEC, DriftAction,
    DriftDecision, NUDGE_STEP, evaluate_drift,
};
pub use state::{Rooms, RoomsWeak};
pub use timing::Timing;
pub use types::{
    CHAT_KEY, FREE_CAPACITY, FREE_MODS_MAX, NOTICE_EVENT, OPEN_KEY, OpenRoomItem, OpenRoomTrack,
    RoomChatLink, RoomChatState, RoomError, RoomExit, RoomHandoff, RoomLinkBlock,
    RoomMemberActions, RoomMemberRole, RoomMemberView, RoomModAction, RoomNotice, RoomNoticeKind,
    RoomOpenList, RoomPerks, RoomPhase, RoomPlaybackStatus, RoomPlaybackView, RoomRole,
    RoomSeatsState, RoomState, RoomSuggestion, RoomSync, RoomSyncBadge, RoomSyncBadgeKind,
    RoomSyncStats, RoomSyncStatus, RoomSyncTone, STAR_CAPACITY, STAR_MODS_MAX, STATE_KEY, SYNC_KEY,
};

pub struct Deps {
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub chat: Option<Chat>,
    pub timing: Timing,
    pub clock: WallClock,
}

impl Deps {
    pub fn new(api: Api, auth: Auth, player: Player, settings: SettingsHandle) -> Self {
        Self {
            api,
            auth,
            player,
            settings,
            chat: None,
            timing: Timing::default(),
            clock: WallClock::System,
        }
    }
}

pub fn register(app: &mut Builder, deps: Deps) -> Rooms {
    let slices = Slices {
        state: app.slice(STATE_KEY, RoomState::default()),
        sync: app.slice(SYNC_KEY, RoomSync::default()),
        open: app.slice(OPEN_KEY, RoomOpenList::default()),
        chat: app.slice(CHAT_KEY, RoomChatState::default()),
        notice: app.event(NOTICE_EVENT),
    };
    let api = RoomsApi::new(
        deps.api,
        deps.clock.clone(),
        deps.timing.poll_timeout,
        deps.timing.quick_timeout,
    );
    let (view_tx, _) = watch::channel(None);
    let rooms = Rooms(Arc::new(Inner {
        api,
        auth: deps.auth,
        player: deps.player,
        settings: deps.settings,
        chat: deps.chat,
        app_store: app.store().clone(),
        runtime: app.runtime().clone(),
        clock: deps.clock,
        timing: deps.timing,
        slices,
        data: Mutex::new(SessionData::default()),
        room_notify: Arc::new(Notify::new()),
        view_tx,
        publish_lock: Arc::new(tokio::sync::Mutex::new(())),
    }));
    app.provide(rooms.clone());
    rpc::register(app);
    rooms.start_watchers();
    rooms
}
