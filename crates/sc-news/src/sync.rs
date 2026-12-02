use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::stream::{self, StreamExt};

use crate::cache::{media_file_name, sniff_matches_ext};
use crate::filter::{PendingMedia, latch_candidates};
use crate::handle::Inner;
use crate::model::NewsStatus;
use crate::parse::parse_index;
use crate::rules::{INDEX_MAX_BYTES, MEDIA_MAX_BYTES};
use crate::store;

const MEDIA_CONCURRENCY: usize = 2;

pub(crate) fn index_url(raw_base: &str) -> String {
    format!(
        "{}/refs/heads/news-dist/v1/index.json",
        raw_base.trim_end_matches('/')
    )
}

pub(crate) fn media_url(raw_base: &str, rev: &str, item_id: &str, path: &str) -> String {
    format!(
        "{}/{rev}/news/{item_id}/{path}",
        raw_base.trim_end_matches('/')
    )
}

pub(crate) async fn refresh(inner: &Arc<Inner>, manual: bool, startup: bool) {
    let _guard = inner.fetch_lock.lock().await;
    let now_mono = inner.config.clock.now_mono_ms();
    if manual {
        let throttled = {
            let mut state = inner.lock_state();
            let gap = inner.config.manual_throttle.as_millis() as u64;
            if state
                .last_manual_mono_ms
                .is_some_and(|prev| now_mono.saturating_sub(prev) < gap)
            {
                true
            } else {
                state.last_manual_mono_ms = Some(now_mono);
                false
            }
        };
        if throttled {
            return;
        }
    }

    {
        let mut state = inner.lock_state();
        state.status = NewsStatus::Loading;
        state.last_attempt_mono_ms = Some(now_mono);
    }
    inner.republish();

    let url = index_url(inner.fetcher.raw_base());
    let fetched = inner.fetcher.fetch(&url, INDEX_MAX_BYTES, None).await;
    let parsed = match fetched {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .ok()
            .and_then(|value| parse_index(&value))
            .map(|index| (bytes, index)),
        Err(error) => {
            tracing::warn!(%error, "[News] index fetch failed");
            None
        }
    };

    let Some((raw_bytes, index)) = parsed else {
        {
            let mut state = inner.lock_state();
            state.status = NewsStatus::Error;
            state.last_fetch_failed = true;
            if startup {
                state.launch_window_open = false;
            }
        }
        inner.republish();
        return;
    };

    if let Err(error) = inner.cache.save_index(&raw_bytes).await {
        tracing::warn!(%error, "[News] failed to save cached index");
    }

    let keep_media: HashSet<String> = index
        .items
        .iter()
        .flat_map(|item| item.media.iter())
        .filter_map(|m| media_file_name(&m.sha256, &m.path))
        .collect();
    let _ = inner.cache.gc_media(&keep_media).await;

    let now_unix = inner.config.clock.now_unix_ms();
    store::set_checked_at(&inner.doc, now_unix);

    let after_mono = inner.config.clock.now_mono_ms();
    let launch_limit = inner.config.launch_window.as_millis() as u64;
    let ctx = inner.target_context();
    let doc = inner.doc.get();
    {
        let mut state = inner.lock_state();
        state.cached_media.retain(|name| keep_media.contains(name));
        state.last_fetch_failed = false;
        state.status = NewsStatus::Ready;
        if state.launch_window_open {
            if after_mono.saturating_sub(inner.started_mono_ms) <= launch_limit {
                for id in latch_candidates(&index, &ctx, &doc) {
                    state.latched.insert(id);
                }
            }
            state.launch_window_open = false;
        }
        state.index = Some(index);
    }

    let pending = inner.republish();
    spawn_media_prefetch(inner, pending);
}

pub(crate) fn spawn_media_prefetch(inner: &Arc<Inner>, pending: Vec<PendingMedia>) {
    if pending.is_empty() {
        return;
    }
    let weak = Arc::downgrade(inner);
    let task = inner.runtime.spawn(async move {
        prefetch_media(weak, pending).await;
    });
    let mut state = inner.lock_state();
    if let Some(prev) = state.media_task.replace(task.abort_handle()) {
        prev.abort();
    }
}

async fn prefetch_media(weak: Weak<Inner>, pending: Vec<PendingMedia>) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let fetcher = inner.fetcher.clone();
    let cache = inner.cache.clone();
    let mut stream = stream::iter(pending)
        .map(move |item| {
            let fetcher = fetcher.clone();
            let cache = cache.clone();
            async move {
                let url = media_url(fetcher.raw_base(), &item.rev, &item.item_id, &item.path);
                let bytes = match fetcher
                    .fetch(&url, MEDIA_MAX_BYTES, Some(&item.sha256))
                    .await
                {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        tracing::debug!(
                            item = %item.item_id,
                            path = %item.path,
                            %error,
                            "[News] media download failed"
                        );
                        return None;
                    }
                };
                if !sniff_matches_ext(&bytes, &item.path) {
                    tracing::warn!(
                        item = %item.item_id,
                        path = %item.path,
                        "[News] rejecting media with mismatched magic bytes"
                    );
                    return None;
                }
                if let Err(error) = cache.save_media(&item.file_name, &bytes).await {
                    tracing::warn!(%error, "[News] failed to cache media file");
                    return None;
                }
                Some(item.file_name)
            }
        })
        .buffer_unordered(MEDIA_CONCURRENCY);

    drop(inner);
    while let Some(saved) = stream.next().await {
        let Some(file_name) = saved else {
            continue;
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let inserted = inner.lock_state().cached_media.insert(file_name);
        if inserted {
            inner.republish();
        }
    }
}

pub(crate) fn spawn_background_poll(inner: &Arc<Inner>) -> tokio::task::AbortHandle {
    let startup_delay = inner.config.startup_delay;
    let initial_sleep = (!startup_delay.is_zero()).then(|| inner.config.clock.sleep(startup_delay));
    let clock = Arc::clone(&inner.config.clock);
    let weak = Arc::downgrade(inner);
    inner
        .runtime
        .spawn(async move {
            if let Some(sleep) = initial_sleep {
                sleep.await;
            }
            let Some(inner) = weak.upgrade() else {
                return;
            };
            refresh(&inner, false, true).await;
            let base_interval = inner.config.check_interval;
            let jitter_max = inner.config.check_jitter;
            drop(inner);

            loop {
                let extra_ms = if jitter_max.is_zero() {
                    0
                } else {
                    fastrand::u64(0..=jitter_max.as_millis() as u64)
                };
                let delay = base_interval + Duration::from_millis(extra_ms);
                clock.sleep(delay).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                refresh(&inner, false, false).await;
            }
        })
        .abort_handle()
}
