mod anchor;
mod cache;
mod curtain;
#[cfg(test)]
mod curtain_tests;
mod desk;
mod effects;
mod fetch;
mod loader;
mod lru;
mod pick;
mod ranges;
mod reconcile;
mod reel;
#[cfg(test)]
mod reel_tests;
mod report;
mod route;
mod rpc;
mod run;
mod source;
mod state;
mod sync;
mod text;
mod types;
mod video;
mod waiters;

use std::path::PathBuf;
use std::sync::Arc;

use sc_app::Builder;
use sc_net::Net;
use sc_player::Player;
use sc_settings::SettingsHandle;

pub use cache::VideoCache;
pub use curtain::CurtainTiming;
pub use fetch::{FetchTiming, MAX_BYTES};
pub use pick::{PickedVideo, parse_kind, pick_video, video_order};
pub use route::serve_with;
pub use source::{SourceRule, file_name, is_file_name, route_url};
pub use state::{Timing, WallClock};
pub use sync::{
    DRIFT_HOLD_SEC, DRIFT_JUMP_SEC, DRIFT_SETTLED_SEC, NUDGE, SyncDecision, Target, extrapolate,
    signed_drift, sync_step, video_target,
};
pub use text::{badge_label, kind_label, status_label};
pub use types::{
    NOW_KEY, SYNC_KEY, VIDEO_ROUTE, VideoClaimArgs, VideoCurtain, VideoEnvArgs, VideoErrorArgs,
    VideoFit, VideoHost, VideoLimitArgs, VideoNow, VideoReleaseArgs, VideoReportArgs,
    VideoRetryArgs, VideoStatus, VideoSync, VideoSyncPhase, VideoUrlArgs,
};
pub use video::Video;

pub struct Deps {
    pub net: Net,
    pub player: Player,
    pub settings: SettingsHandle,
    pub dir: Option<PathBuf>,
    pub source: SourceRule,
    pub timing: Timing,
    pub clock: WallClock,
}

impl Deps {
    pub fn new(net: Net, player: Player, settings: SettingsHandle) -> Self {
        Self {
            net,
            player,
            settings,
            dir: None,
            source: SourceRule::Storage,
            timing: Timing::default(),
            clock: WallClock::System,
        }
    }
}

pub fn register(app: &mut Builder, deps: Deps) -> Video {
    let dir = deps
        .dir
        .unwrap_or_else(|| app.config().cache_dir.join(VIDEO_ROUTE));
    let cache = VideoCache::init(
        dir,
        deps.net,
        deps.source,
        deps.timing.fetch,
        app.runtime().clone(),
    );
    cache.start();
    let now = app.slice(NOW_KEY, VideoNow::default());
    let sync = app.slice(SYNC_KEY, VideoSync::default());
    let events = deps.player.subscribe();
    let video = Video::new(
        cache,
        deps.player,
        deps.settings,
        app.window().clone(),
        app.store().clone(),
        app.runtime().clone(),
        now,
        sync,
        deps.timing,
        deps.clock,
    );
    let bus = app.store().bus().subscribe();
    let weak = Arc::downgrade(&video.0);
    let wake = video.0.wake.clone();
    app.provide(video.clone());
    app.route(VIDEO_ROUTE, route::serve);
    rpc::register_methods(app);
    app.runtime().spawn(run::run(weak, wake, events, bus));
    video
}
