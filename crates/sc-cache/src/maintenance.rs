use std::time::Duration;

use sc_app::{Change, WINDOW_KEY, WindowState};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until, timeout};

use crate::blocking::blocking;
use crate::cache::{Cache, CacheWeak};
use crate::prefs::{LimitAction, Prefs, limit_action};

const TICK: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_millis(800);
const IMAGES_FIRST: Duration = Duration::from_secs(30);
const IMAGES_EVERY: Duration = Duration::from_secs(15 * 60);

pub(crate) fn start(
    cache: &Cache,
    runtime: &Handle,
    changes: Receiver<Change>,
) -> Vec<AbortHandle> {
    let audio_prefs = cache.prefs.clone();
    let initial_visible = cache.window.read(|state| state.visible);
    let audio = runtime
        .spawn(audio_loop(
            cache.downgrade(),
            audio_prefs,
            initial_visible,
            changes,
        ))
        .abort_handle();
    let mut image_prefs = cache.prefs.clone();
    let initial_image_limit = image_prefs.borrow_and_update().image_limit_mb;
    let images = runtime
        .spawn(image_loop(
            cache.downgrade(),
            image_prefs,
            initial_image_limit,
        ))
        .abort_handle();
    vec![audio, images]
}

async fn audio_loop(
    weak: CacheWeak,
    mut prefs: watch::Receiver<Prefs>,
    mut visible: bool,
    mut changes: Receiver<Change>,
) {
    let mut tick = interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tick.tick().await;
    if let Some(cache) = weak.upgrade() {
        cache.maintenance_pass().await;
    } else {
        return;
    }
    loop {
        tokio::select! {
            changed = prefs.changed() => {
                if changed.is_err() {
                    return;
                }
                loop {
                    match timeout(SETTLE, prefs.changed()).await {
                        Ok(Ok(())) => {}
                        Ok(Err(_)) => return,
                        Err(_) => break,
                    }
                }
                let Some(cache) = weak.upgrade() else {
                    return;
                };
                cache.maintenance_pass().await;
                tick.reset();
            }
            _ = tick.tick(), if visible => {
                let Some(cache) = weak.upgrade() else {
                    return;
                };
                cache.maintenance_pass().await;
            }
            change = changes.recv() => {
                let shown = match change {
                    Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => is_visible(&slice.value),
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => {
                        let Some(cache) = weak.upgrade() else {
                            return;
                        };
                        cache.window.read(|state| state.visible)
                    }
                    Err(RecvError::Closed) => return,
                };
                if shown && !visible {
                    let Some(cache) = weak.upgrade() else {
                        return;
                    };
                    cache.maintenance_pass().await;
                    tick.reset();
                }
                visible = shown;
            }
        }
    }
}

fn is_visible(value: &Value) -> bool {
    serde_json::from_value::<WindowState>(value.clone()).is_ok_and(|state| state.visible)
}

async fn image_loop(weak: CacheWeak, mut prefs: watch::Receiver<Prefs>, mut last_limit: i32) {
    let mut next = Instant::now() + IMAGES_FIRST;
    loop {
        tokio::select! {
            () = sleep_until(next) => {
                let Some(cache) = weak.upgrade() else {
                    return;
                };
                trim_images(&cache).await;
                next = Instant::now() + IMAGES_EVERY;
            }
            changed = prefs.changed() => {
                if changed.is_err() {
                    return;
                }
                let mut limit = prefs.borrow_and_update().image_limit_mb;
                if limit == last_limit {
                    continue;
                }
                loop {
                    match timeout(SETTLE, prefs.changed()).await {
                        Ok(Ok(())) => limit = prefs.borrow_and_update().image_limit_mb,
                        Ok(Err(_)) => return,
                        Err(_) => break,
                    }
                }
                if limit == last_limit {
                    continue;
                }
                last_limit = limit;
                let Some(cache) = weak.upgrade() else {
                    return;
                };
                trim_images(&cache).await;
                next = Instant::now() + IMAGES_EVERY;
            }
        }
    }
}

async fn trim_images(cache: &Cache) {
    let limit = cache.prefs.borrow().image_limit_mb;
    if limit > 0
        && let Err(error) = cache.net.enforce_cache_limit(limit as u64).await
    {
        tracing::warn!("[Cache] image cache trim failed: {error}");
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
