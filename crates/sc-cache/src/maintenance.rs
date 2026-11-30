use std::time::Duration;

use tokio::runtime::Handle;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::blocking::blocking;
use crate::cache::Cache;
use crate::prefs::{LimitAction, limit_action};

const TICK: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_millis(800);
const IMAGES_FIRST: Duration = Duration::from_secs(30);
const IMAGES_EVERY: Duration = Duration::from_secs(15 * 60);

pub(crate) fn start(cache: &Cache, runtime: &Handle) {
    runtime.spawn(audio_loop(cache.clone()));
    runtime.spawn(image_loop(cache.clone()));
}

async fn audio_loop(cache: Cache) {
    let mut prefs = cache.prefs.clone();
    let mut visible = cache.visible.subscribe();
    let mut tick = interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tick.tick().await;
    cache.maintenance_pass().await;
    loop {
        tokio::select! {
            changed = prefs.changed() => {
                if changed.is_err() {
                    return;
                }
                while timeout(SETTLE, prefs.changed()).await.is_ok() {}
                cache.maintenance_pass().await;
                tick.reset();
            }
            _ = tick.tick(), if *visible.borrow() => cache.maintenance_pass().await,
            changed = visible.changed() => {
                if changed.is_err() {
                    return;
                }
                if *visible.borrow_and_update() {
                    cache.maintenance_pass().await;
                    tick.reset();
                }
            }
        }
    }
}

async fn image_loop(cache: Cache) {
    sleep(IMAGES_FIRST).await;
    loop {
        let limit = cache.prefs.borrow().image_limit_mb;
        if limit > 0
            && let Err(error) = cache.net.enforce_cache_limit(limit as u64).await
        {
            tracing::warn!("[Cache] image cache trim failed: {error}");
        }
        sleep(IMAGES_EVERY).await;
    }
}

impl Cache {
    pub(crate) async fn maintenance_pass(&self) {
        let limit = self.prefs.borrow().audio_limit_mb;
        let playing = self.playing.borrow().clone();
        let cache = self.clone();
        let done = match limit_action(limit) {
            LimitAction::Nothing => return,
            LimitAction::PurgePlayed => {
                blocking(move || {
                    cache.purge_played(playing.as_deref());
                })
                .await
            }
            LimitAction::Trim { limit_mb } => blocking(move || cache.enforce_limit(limit_mb)).await,
        };
        if let Err(error) = done {
            tracing::warn!("[Cache] maintenance pass failed: {error}");
        }
    }
}
