mod actions;
mod cache;
mod catalog;
mod clock;
mod filter;
mod handle;
mod legacy;
mod markdown;
mod model;
mod parse;
mod parse_action_targets;
mod parse_actions;
mod parse_fields;
mod parse_media;
mod rpc;
mod rules;
mod rules_ids;
mod store;
mod sync;
mod target;
mod watch;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_app::{App, Builder};
use sc_auth::Auth;
use sc_net::{Net, RawFetcher};
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Store};

use crate::actions::capture_methods;
use crate::cache::NewsCache;
use crate::filter::{latch_candidates, render};
use crate::handle::{Inner, State, read_lang};
use crate::target::TargetContext;

pub use cache::{NEWS_MEDIA_ROUTE, NEWS_MEDIA_URL_PREFIX};
pub use catalog::{
    LocalizedText, NewsActionDef as ParsedNewsAction, NewsIndex as ParsedNewsIndex,
    NewsKind as ParsedNewsKind, NewsMediaRef, NewsStyle, NewsTarget, NewsWindow, RawNewsItem,
    RevokedNews,
};
pub use clock::{Clock, SystemClock};
pub use handle::NewsHandle;
pub use markdown::parse_markdown;
pub use model::{
    NewsActArgs, NewsActResult, NewsAction, NewsActionKind, NewsActionStyle, NewsAnnouncement,
    NewsAnnouncementSlice, NewsBanner, NewsBannerSlice, NewsBlock, NewsChannelSlice, NewsFeedSlice,
    NewsIdArgs, NewsInline, NewsMarkReadArgs, NewsMedia, NewsMediaRole, NewsMessage, NewsNavigate,
    NewsPage, NewsPreview, NewsRefreshArgs, NewsSettingsPlace, NewsStatus, NewsTone,
};
pub use parse::parse_index;
pub use store::DISCORD_NEWS_ID;

pub const DEFAULT_NEWS_RAW_BASE: &str =
    "https://raw.githubusercontent.com/zxcloli666/SoundCloud-Desktop";
pub const CHANNEL_KEY: &str = "news.channel";
pub const FEED_KEY: &str = "news.feed";
pub const ANNOUNCEMENT_KEY: &str = "news.announcement";
pub const BANNER_KEY: &str = "news.banner";
pub const NAVIGATE_EVENT: &str = "news.navigate";

#[derive(Clone)]
pub struct NewsDeps {
    pub store: Store,
    pub net: Net,
    pub settings: SettingsHandle,
    pub auth: Auth,
}

#[derive(Clone)]
pub struct NewsConfig {
    pub raw_base: String,
    pub os: String,
    pub startup_delay: Duration,
    pub launch_window: Duration,
    pub check_interval: Duration,
    pub check_jitter: Duration,
    pub focus_retry_gap: Duration,
    pub manual_throttle: Duration,
    pub window_cap: Duration,
    pub clock: Arc<dyn Clock>,
}

impl Default for NewsConfig {
    fn default() -> Self {
        Self {
            raw_base: DEFAULT_NEWS_RAW_BASE.to_owned(),
            os: std::env::consts::OS.to_owned(),
            startup_delay: Duration::from_secs(3),
            launch_window: Duration::from_secs(30),
            check_interval: Duration::from_secs(45 * 60),
            check_jitter: Duration::from_secs(15 * 60),
            focus_retry_gap: Duration::from_secs(5 * 60),
            manual_throttle: Duration::from_secs(30),
            window_cap: Duration::from_secs(24 * 60 * 60),
            clock: Arc::new(SystemClock::new()),
        }
    }
}

pub fn register(
    app: &mut Builder,
    deps: NewsDeps,
    config: NewsConfig,
) -> Result<NewsHandle, StoreError> {
    let data_dir = app.config().data_dir.clone();
    let app_version = app.config().version.clone();
    let runtime = app.runtime().clone();
    let now_unix = config.clock.now_unix_ms();
    let started_mono = config.clock.now_mono_ms();

    let doc = store::open_doc(&deps.store, &data_dir, now_unix)?;
    let cache = NewsCache::new(&data_dir);
    let cached_index = cache.load_index_sync();
    let cached_media = cache.scan_media_sync();
    let lang = read_lang(&deps.settings);
    let session = deps.auth.session();
    let ctx = TargetContext {
        app_version: app_version.clone(),
        os: config.os.clone(),
        lang,
        logged_in: session.logged_in,
        premium: session.premium,
        now_unix_ms: now_unix,
    };
    let doc_snap = doc.get();
    let mut latched = HashSet::new();
    if let Some(index) = cached_index.as_ref() {
        for id in latch_candidates(index, &ctx, &doc_snap) {
            latched.insert(id);
        }
    }
    let initial_status = if cached_index.is_some() {
        NewsStatus::Ready
    } else {
        NewsStatus::Idle
    };
    let methods = HashSet::new();
    let initial = render(
        cached_index.as_ref(),
        &ctx,
        &doc_snap,
        &latched,
        &cached_media,
        &methods,
        initial_status,
    );

    let channel_slice = app.slice(CHANNEL_KEY, initial.channel);
    let feed_slice = app.slice(FEED_KEY, initial.feed);
    let announcement_slice = app.slice(ANNOUNCEMENT_KEY, initial.announcement);
    let banner_slice = app.slice(BANNER_KEY, initial.banner);
    let window_slice = app.window().clone();
    let navigate = app.event(NAVIGATE_EVENT);
    cache::register_route(app, cache.media_dir().to_path_buf());

    let bus_rx = app.store().bus().subscribe();
    let auth_rx = deps.auth.subscribe();
    let fetcher = RawFetcher::new(deps.net, config.raw_base.clone());

    let inner = Arc::new(Inner {
        app_version,
        doc,
        settings: deps.settings,
        auth: deps.auth,
        fetcher,
        cache,
        config,
        runtime: runtime.clone(),
        started_mono_ms: started_mono,
        channel_slice,
        feed_slice,
        announcement_slice,
        banner_slice,
        window_slice,
        navigate,
        fetch_lock: tokio::sync::Mutex::new(()),
        state: Mutex::new(State {
            lang,
            index: cached_index,
            status: initial_status,
            latched,
            launch_window_open: true,
            cached_media,
            methods,
            active_actions: initial.active_actions,
            last_fetch_failed: false,
            last_attempt_mono_ms: None,
            last_manual_mono_ms: None,
            tasks: Vec::new(),
            window_task: None,
            media_task: None,
        }),
    });

    watch::arm_window_timer(&inner, initial.next_boundary_ms);
    let bus_task = runtime.spawn(watch::watch_bus(Arc::downgrade(&inner), bus_rx));
    let auth_task = runtime.spawn(watch::watch_auth(Arc::downgrade(&inner), auth_rx));
    let poll_task = sync::spawn_background_poll(&inner);
    {
        let mut state = inner.lock_state();
        state.tasks.push(bus_task.abort_handle());
        state.tasks.push(auth_task.abort_handle());
        state.tasks.push(poll_task);
    }
    sync::spawn_media_prefetch(&inner, initial.pending_media);

    let handle = NewsHandle(inner);
    app.provide(handle.clone());
    rpc::register_methods(app);
    Ok(handle)
}

pub fn bind(app: &App) {
    let handle = app.state::<NewsHandle>();
    let methods = capture_methods(app);
    {
        let mut state = handle.0.lock_state();
        state.methods = methods;
    }
    let pending = handle.0.republish();
    sync::spawn_media_prefetch(&handle.0, pending);
}
