mod drain;
mod items;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_store::{Doc, Error as StoreError, Migrations, Store};
use serde_json::Value;
use tokio::sync::Notify;

use crate::clock::now_ms;
use crate::player::lock;
use items::{BASE_BACKOFF_MS, DOC_NAME, DOC_VERSION, prune_and_cap};

pub(crate) use drain::run;
pub(crate) use items::{TelemetryDoc, TelemetryItem, is_retryable};

const RESOLVED_CAP: usize = 64;

pub(crate) struct TelemetryQueue {
    doc: Doc<TelemetryDoc>,
    notify: Arc<Notify>,
    resolved: Mutex<VecDeque<(String, String)>>,
    api: Api,
    base_backoff_ms: AtomicU64,
}

impl TelemetryQueue {
    pub(crate) fn open(store: &Store, api: Api) -> Result<Self, StoreError> {
        let doc = store.doc_with::<TelemetryDoc>(DOC_NAME, Migrations::new(DOC_VERSION))?;
        let now = now_ms();
        doc.update(|state| prune_and_cap(&mut state.items, now));
        Ok(Self {
            doc,
            notify: Arc::new(Notify::new()),
            resolved: Mutex::new(VecDeque::new()),
            api,
            base_backoff_ms: AtomicU64::new(BASE_BACKOFF_MS),
        })
    }

    pub(crate) fn set_retry_base(&self, base: Duration) {
        let ms = u64::try_from(base.as_millis()).unwrap_or(u64::MAX).max(1);
        self.base_backoff_ms.store(ms, Ordering::Relaxed);
    }

    pub(super) fn base_backoff_ms(&self) -> u64 {
        self.base_backoff_ms.load(Ordering::Relaxed)
    }

    pub(crate) async fn flush(&self) -> Result<(), StoreError> {
        self.doc.flush().await
    }

    pub(crate) fn on_online_success(&self) {
        let now = now_ms();
        let mut changed = false;
        self.doc.update(|state| {
            for item in &mut state.items {
                if item.next_retry_ms() > now {
                    item.set_next_retry_ms(now);
                    changed = true;
                }
            }
        });
        if changed || self.doc.read(|state| !state.items.is_empty()) {
            self.notify.notify_one();
        }
    }

    pub(crate) fn enqueue_history(&self, local_id: String, body: Value) {
        let now = now_ms();
        let delay = self.base_backoff_ms();
        self.doc.update(|state| {
            prune_and_cap(&mut state.items, now);
            state.items.push(TelemetryItem::History {
                local_id,
                body,
                listened_ms: None,
                created_at_ms: now,
                attempts: 1,
                next_retry_ms: now.saturating_add(delay),
            });
            prune_and_cap(&mut state.items, now);
        });
        self.notify.notify_one();
    }

    pub(crate) fn attach_listened(&self, local_id: &str, ms: u64) {
        if ms == 0 {
            return;
        }
        let mut updated = false;
        self.doc.update(|state| {
            for item in &mut state.items {
                if let TelemetryItem::History {
                    local_id: id,
                    listened_ms,
                    ..
                } = item
                    && id == local_id
                {
                    *listened_ms = Some(listened_ms.unwrap_or(0).max(ms));
                    updated = true;
                    break;
                }
            }
        });
        if updated {
            return;
        }
        let server_id = lock(&self.resolved)
            .iter()
            .rev()
            .find(|(local, _)| local == local_id)
            .map(|(_, server)| server.clone());
        if let Some(server_id) = server_id {
            self.enqueue_listened_at(server_id, ms, now_ms());
        }
    }

    pub(crate) fn enqueue_listened(&self, history_id: String, ms: u64) {
        if ms == 0 {
            return;
        }
        self.enqueue_listened_at(
            history_id,
            ms,
            now_ms().saturating_add(self.base_backoff_ms()),
        );
    }

    fn enqueue_listened_at(&self, history_id: String, ms: u64, next_retry_ms: u64) {
        let now = now_ms();
        self.doc.update(|state| {
            prune_and_cap(&mut state.items, now);
            for item in &mut state.items {
                if let TelemetryItem::Listened {
                    history_id: id,
                    listened_ms,
                    next_retry_ms: retry_at,
                    ..
                } = item
                    && *id == history_id
                {
                    *listened_ms = (*listened_ms).max(ms);
                    *retry_at = (*retry_at).min(next_retry_ms);
                    return;
                }
            }
            state.items.push(TelemetryItem::Listened {
                history_id,
                listened_ms: ms,
                created_at_ms: now,
                attempts: if next_retry_ms > now { 1 } else { 0 },
                next_retry_ms,
            });
            prune_and_cap(&mut state.items, now);
        });
        self.notify.notify_one();
    }

    pub(crate) fn enqueue_event(&self, body: Value) {
        let now = now_ms();
        let delay = self.base_backoff_ms();
        self.doc.update(|state| {
            prune_and_cap(&mut state.items, now);
            state.items.push(TelemetryItem::Event {
                body,
                created_at_ms: now,
                attempts: 1,
                next_retry_ms: now.saturating_add(delay),
            });
            prune_and_cap(&mut state.items, now);
        });
        self.notify.notify_one();
    }

    fn remember_resolved(&self, local_id: String, server_id: String) {
        let mut resolved = lock(&self.resolved);
        if resolved.len() >= RESOLVED_CAP {
            resolved.pop_front();
        }
        resolved.push_back((local_id, server_id));
    }
}
