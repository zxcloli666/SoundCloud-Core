use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_app::{Change, WINDOW_KEY};
use sc_auth::AuthChange;
use serde_json::Value;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use crate::handle::Inner;
use crate::sync;

pub(crate) fn arm_window_timer(inner: &Arc<Inner>, next_boundary_ms: Option<u64>) {
    let mut state = inner.lock_state();
    if let Some(prev) = state.window_task.take() {
        prev.abort();
    }
    let Some(boundary) = next_boundary_ms else {
        return;
    };
    let now = inner.config.clock.now_unix_ms();
    let cap_ms = inner.config.window_cap.as_millis() as u64;
    let wait_ms = boundary.saturating_sub(now).min(cap_ms);
    let sleep = inner.config.clock.sleep(Duration::from_millis(wait_ms));
    let weak = Arc::downgrade(inner);
    let handle = inner.runtime.spawn(async move {
        sleep.await;
        if let Some(inner) = weak.upgrade() {
            let pending = inner.republish();
            sync::spawn_media_prefetch(&inner, pending);
        }
    });
    state.window_task = Some(handle.abort_handle());
}

pub(crate) async fn watch_bus(weak: Weak<Inner>, mut changes: Receiver<Change>) {
    let mut was_focused = weak
        .upgrade()
        .map(|inner| inner.window_slice.get().focused)
        .unwrap_or(false);
    loop {
        let change = match changes.recv().await {
            Ok(change) => change,
            Err(RecvError::Lagged(_)) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                inner.on_settings_changed();
                was_focused = inner.window_slice.get().focused;
                continue;
            }
            Err(RecvError::Closed) => return,
        };
        let Change::Slice(slice) = change else {
            continue;
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        if &*slice.key == sc_settings::SLICE_KEY {
            inner.on_settings_changed();
        } else if &*slice.key == WINDOW_KEY {
            let focused = slice
                .value
                .get("focused")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| inner.window_slice.get().focused);
            let gained_focus = !was_focused && focused;
            was_focused = focused;
            if gained_focus {
                maybe_focus_retry(&inner);
            }
        }
    }
}

fn maybe_focus_retry(inner: &Arc<Inner>) {
    let now_mono = inner.config.clock.now_mono_ms();
    let gap = inner.config.focus_retry_gap.as_millis() as u64;
    let should_retry = {
        let state = inner.lock_state();
        state.last_fetch_failed
            && state
                .last_attempt_mono_ms
                .is_none_or(|prev| now_mono.saturating_sub(prev) >= gap)
    };
    if should_retry {
        let weak = Arc::downgrade(inner);
        inner.runtime.spawn(async move {
            if let Some(inner) = weak.upgrade() {
                sync::refresh(&inner, false, false).await;
            }
        });
    }
}

pub(crate) async fn watch_auth(weak: Weak<Inner>, mut rx: Receiver<AuthChange>) {
    loop {
        match rx.recv().await {
            Ok(AuthChange::SignedIn | AuthChange::SignedOut | AuthChange::Premium(_))
            | Err(RecvError::Lagged(_)) => {}
            Ok(AuthChange::Recovered) => continue,
            Err(RecvError::Closed) => return,
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let pending = inner.republish();
        sync::spawn_media_prefetch(&inner, pending);
    }
}
