#![allow(dead_code, unused_imports)]

pub mod helpers;
pub mod server;

use std::path::{Path, PathBuf};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_player::{Player, Timing as PlayerTiming};
use sc_settings::SettingsHandle;
use sc_store::Store;
use sc_video::{CurtainTiming, Deps, SourceRule, Timing, Video, WallClock};
use tempfile::TempDir;

pub use helpers::{
    header, read_body, seed_cached, serve_video, track, vid, wait_disk, wait_now, wait_sync,
};
pub use server::{VideoReply, VideoServer};

pub fn calm() -> Timing {
    let hour = Duration::from_secs(3600);
    Timing {
        curtain: CurtainTiming {
            load_mark_delay: hour,
            stall: hour,
            ..CurtainTiming::default()
        },
        ..Timing::default()
    }
}

pub struct Harness {
    pub app: App,
    pub player: Player,
    pub settings: SettingsHandle,
    pub video: Video,
    pub dir: TempDir,
}

impl Harness {
    pub fn build(base: &str, timing: Timing) -> Self {
        Self::build_with(base, timing, WallClock::held(1_700_000_000_000), None)
    }

    pub fn build_with(
        base: &str,
        timing: Timing,
        clock: WallClock,
        cache_dir: Option<PathBuf>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (app, player, settings, video) = build_in(dir.path(), base, timing, clock, cache_dir);
        Self {
            dir,
            app,
            player,
            settings,
            video,
        }
    }

    pub fn restart(&self, base: &str, timing: Timing) -> (App, Player, SettingsHandle, Video) {
        build_in(
            self.dir.path(),
            base,
            timing,
            WallClock::held(1_700_000_000_000),
            None,
        )
    }
}

pub fn build_in(
    root: &Path,
    base: &str,
    timing: Timing,
    clock: WallClock,
    cache_dir: Option<PathBuf>,
) -> (App, Player, SettingsHandle, Video) {
    let store = Store::new(root.join("data"), tokio::runtime::Handle::current())
        .with_throttle(Duration::ZERO);
    let net = net(root);
    let mut builder = app_builder(root);
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let api = Api::new(net.clone(), endpoints(base, base, base));
    sc_api::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, PlayerTiming::default()).unwrap();
    let mut deps = Deps::new(net, player.clone(), settings.clone());
    deps.dir = cache_dir;
    deps.source = SourceRule::Origin(base.to_string());
    deps.timing = timing;
    deps.clock = clock;
    let video = sc_video::register(&mut builder, deps);
    let app = builder.build();
    (app, player, settings, video)
}
