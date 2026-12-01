use std::time::Duration;

use sc_app::{Change, Slice, WINDOW_KEY, WindowState};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::blocking::blocking;
use crate::cache::Cache;
use crate::prefs::{LimitAction, limit_action};

const TICK: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_millis(800);
const IMAGES_FIRST: Duration = Duration::from_secs(30);
const IMAGES_EVERY: Duration = Duration::from_secs(15 * 60);

pub(crate) fn start(
    cache: &Cache,
    runtime: &Handle,
    window: &Slice<WindowState>,
    changes: Receiver<Change>,
) {
    runtime.spawn(audio_loop(cache.clone(), window.clone(), changes));
    runtime.spawn(image_loop(cache.clone()));
}

async fn audio_loop(cache: Cache, window: Slice<WindowState>, mut changes: Receiver<Change>) {
    let mut prefs = cache.prefs.clone();
    let mut visible = window.read(|state| state.visible);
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
            _ = tick.tick(), if visible => cache.maintenance_pass().await,
            change = changes.recv() => {
                let shown = match change {
                    Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => is_visible(&slice.value),
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => window.read(|state| state.visible),
                    Err(RecvError::Closed) => return,
                };
                if shown && !visible {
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
