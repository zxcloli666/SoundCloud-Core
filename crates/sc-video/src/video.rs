use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{Slice, Store as AppStore, WindowState};
use sc_player::Player;
use sc_settings::{CACHE_UNLIMITED, SettingsHandle};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::cache::VideoCache;
use crate::curtain::{Claims, CurtainState};
use crate::source::route_url;
use crate::state::{AudioClock, State, Timing, WallClock, read_player_clock, record_failure};
use crate::sync::safe_rate;
use crate::types::{VideoEnvArgs, VideoErrorArgs, VideoHost, VideoNow, VideoSync};

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub cache: Arc<VideoCache>,
    pub player: Player,
    pub settings: SettingsHandle,
    pub window: Slice<WindowState>,
    pub store: AppStore,
    pub runtime: Handle,
    pub now: Slice<VideoNow>,
    pub sync: Slice<VideoSync>,
    pub timing: Timing,
    pub wake: Arc<Notify>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.cache.shutdown();
        self.wake.notify_one();
    }
}

#[derive(Clone)]
pub struct Video(pub(crate) Arc<Inner>);

impl Video {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cache: Arc<VideoCache>,
        player: Player,
        settings: SettingsHandle,
        window: Slice<WindowState>,
        store: AppStore,
        runtime: Handle,
        now_slice: Slice<VideoNow>,
        sync_slice: Slice<VideoSync>,
        timing: Timing,
        clock: WallClock,
    ) -> Self {
        let now = Instant::now();
        let current = settings.get();
        let visible = window.read(|w| w.visible);
        let mut audio = AudioClock::new(now);
        if let Some(clock) = read_player_clock(&store) {
            audio.pos = clock.pos;
            audio.rate = safe_rate(clock.rate);
            audio.playing = clock.playing;
        }
        let state = State {
            clock,
            audio,
            audio_jumped: false,
            last_jump_pos: None,
            visible,
            h264: true,
            reduced_motion: false,
            was_still: false,
            was_enabled: current.video_enabled,
            last_limit_mb: current.video_cache_limit_mb,
            claims: Claims::default(),
            last_owner: None,
            last_host: VideoHost::of_place(current.video_place),
            curtain: CurtainState::default(),
            failed: HashMap::new(),
            open_seq: 0,
            active: None,
            anchor: VideoSync::default(),
            prefetched_url: None,
        };
        let video = Self(Arc::new(Inner {
            state: Mutex::new(state),
            cache,
            player,
            settings,
            window,
            store,
            runtime,
            now: now_slice,
            sync: sync_slice,
            timing,
            wake: Arc::new(Notify::new()),
        }));
        let weak = Arc::downgrade(&video.0);
        video.0.cache.set_on_commit(Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                Video(inner).spawn_enforce_configured_limit();
            }
        }));
        video
    }

    pub fn cache(&self) -> Arc<VideoCache> {
        self.0.cache.clone()
    }

    pub fn now(&self) -> VideoNow {
        self.0.now.get()
    }

    pub fn sync(&self) -> VideoSync {
        self.0.sync.get()
    }

    pub async fn fetch(&self, url: &str) -> Result<String, String> {
        let name = self.0.cache.open(url).await?;
        Ok(route_url(&name))
    }

    pub fn ahead(&self, url: &str) -> Result<(), String> {
        self.0.cache.load_ahead(url)
    }

    pub async fn cache_size(&self) -> Result<u64, String> {
        self.0.cache.size().await
    }

    pub async fn cache_clear(&self) -> Result<u32, String> {
        let removed = self.0.cache.clear().await?;
        let effects = {
            let mut state = self.state();
            state.prefetched_url = None;
            state.active = None;
            state.curtain.drop_immediate();
            self.reconcile_locked(&mut state, false).1
        };
        self.apply_effects(effects);
        self.wake();
        Ok(removed)
    }

    pub async fn enforce_limit(&self, limit_mb: u64) -> Result<u64, String> {
        let keep = self.active_file_name();
        self.0.cache.enforce_limit(limit_mb, keep).await
    }

    pub fn claim(&self, id: String, host: VideoHost) {
        let effects = {
            let mut state = self.state();
            state.claims.claim(id, host);
            self.reconcile_locked(&mut state, false).1
        };
        self.apply_effects(effects);
        self.wake();
    }

    pub fn release(&self, id: &str) {
        let effects = {
            let mut state = self.state();
            state.claims.release(id);
            self.reconcile_locked(&mut state, false).1
        };
        self.apply_effects(effects);
        self.wake();
    }

    pub fn set_env(&self, args: VideoEnvArgs) {
        let effects = {
            let mut state = self.state();
            if let Some(h264) = args.h264 {
                state.h264 = h264;
            }
            if let Some(reduced_motion) = args.reduced_motion {
                state.reduced_motion = reduced_motion;
            }
            self.reconcile_locked(&mut state, false).1
        };
        self.apply_effects(effects);
        self.wake();
    }

    pub fn retry(&self, track: Option<String>) {
        let effects = {
            let mut state = self.state();
            let urn = track.or_else(|| self.0.player.now().track);
            if let Some(urn) = urn {
                state.failed.remove(&urn);
            } else {
                state.failed.clear();
            }
            self.reconcile_locked(&mut state, false).1
        };
        self.apply_effects(effects);
        self.wake();
    }

    pub fn media_error(&self, args: VideoErrorArgs) {
        let effects = {
            let mut state = self.state();
            let Some(active) = &state.active else {
                return;
            };
            if active.track != args.track {
                return;
            }
            let kind = active.picked.kind;
            tracing::warn!(urn = %args.track, ?kind, reason = %args.reason, "[Video] media error");
            record_failure(&mut state.failed, &args.track, kind);
            state.active = None;
            state.curtain.drop_immediate();
            self.reconcile_locked(&mut state, true).1
        };
        self.apply_effects(effects);
        self.wake();
    }

    pub(crate) fn wake(&self) {
        self.0.wake.notify_one();
    }

    pub(crate) fn spawn_enforce_configured_limit(&self) {
        let limit_mb = self.0.settings.read(|s| s.video_cache_limit_mb);
        if limit_mb <= CACHE_UNLIMITED {
            return;
        }
        let mut limit_bytes = (limit_mb as u64).saturating_mul(1024 * 1024);
        if let Some(cap) = self.0.timing.limit_cap_bytes {
            limit_bytes = limit_bytes.min(cap);
        }
        let keep = self.active_file_name();
        let cache = self.0.cache.clone();
        self.0.runtime.spawn(async move {
            if let Err(err) = cache.enforce_limit_bytes(limit_bytes, keep).await {
                tracing::warn!(error = %err, "[Video] cache trim failed");
            }
        });
    }

    pub(crate) fn active_file_name(&self) -> Option<String> {
        let from_state = self.state().active.as_ref().and_then(|active| {
            active
                .src
                .as_deref()
                .and_then(|src| src.rsplit('/').next())
                .map(str::to_owned)
        });
        from_state.or_else(|| self.0.cache.front_name())
    }

    pub(crate) fn publish_now(&self, next: VideoNow) {
        if self.0.now.read(|known| *known != next) {
            self.0.now.set(next);
        }
    }

    pub(crate) fn publish_sync(&self, next: VideoSync) {
        if self.0.sync.read(|known| *known != next) {
            self.0.sync.set(next);
        }
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
