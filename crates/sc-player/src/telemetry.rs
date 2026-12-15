use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::{Api, ApiError, Call};
use sc_store::{Doc, Error as StoreError, Migrations, Store};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::clock::now_ms;
use crate::player::{PlayerWeak, lock};

const DOC_NAME: &str = "play-telemetry-queue";
const DOC_VERSION: u32 = 1;
const MAX_ENTRIES: usize = 200;
const TTL_MS: u64 = 14 * 24 * 60 * 60 * 1000;
const BASE_BACKOFF_MS: u64 = 5_000;
const MAX_BACKOFF_MS: u64 = 15 * 60 * 1000;
const RESOLVED_CAP: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct TelemetryDoc {
    pub items: Vec<TelemetryItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum TelemetryItem {
    History {
        local_id: String,
        body: Value,
        listened_ms: Option<u64>,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
    Listened {
        history_id: String,
        listened_ms: u64,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
    Event {
        body: Value,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
}

impl TelemetryItem {
    fn created_at_ms(&self) -> u64 {
        match self {
            Self::History { created_at_ms, .. }
            | Self::Listened { created_at_ms, .. }
            | Self::Event { created_at_ms, .. } => *created_at_ms,
        }
    }

    fn next_retry_ms(&self) -> u64 {
        match self {
            Self::History { next_retry_ms, .. }
            | Self::Listened { next_retry_ms, .. }
            | Self::Event { next_retry_ms, .. } => *next_retry_ms,
        }
    }

    fn set_next_retry_ms(&mut self, at: u64) {
        match self {
            Self::History { next_retry_ms, .. }
            | Self::Listened { next_retry_ms, .. }
            | Self::Event { next_retry_ms, .. } => *next_retry_ms = at,
        }
    }

    fn bump_attempt(&mut self, now: u64, retry_after_secs: Option<u64>) {
        let attempts = match self {
            Self::History { attempts, .. }
            | Self::Listened { attempts, .. }
            | Self::Event { attempts, .. } => {
                *attempts = attempts.saturating_add(1);
                *attempts
            }
        };
        let delay = backoff_ms(attempts, retry_after_secs);
        self.set_next_retry_ms(now.saturating_add(delay));
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct HistoryRow {
    id: Option<String>,
}

pub(crate) struct TelemetryQueue {
    doc: Doc<TelemetryDoc>,
    notify: Arc<Notify>,
    resolved: Mutex<VecDeque<(String, String)>>,
    api: Api,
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
        })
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
        self.doc.update(|state| {
            prune_and_cap(&mut state.items, now);
            state.items.push(TelemetryItem::History {
                local_id,
                body,
                listened_ms: None,
                created_at_ms: now,
                attempts: 1,
                next_retry_ms: now.saturating_add(BASE_BACKOFF_MS),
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
        self.enqueue_listened_at(history_id, ms, now_ms().saturating_add(BASE_BACKOFF_MS));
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
        self.doc.update(|state| {
            prune_and_cap(&mut state.items, now);
            state.items.push(TelemetryItem::Event {
                body,
                created_at_ms: now,
                attempts: 1,
                next_retry_ms: now.saturating_add(BASE_BACKOFF_MS),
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

    async fn drain_due(&self) -> Option<u64> {
        loop {
            let now = now_ms();
            self.doc
                .update(|state| prune_and_cap(&mut state.items, now));
            let next = self.doc.read(|state| {
                state
                    .items
                    .iter()
                    .enumerate()
                    .find(|(_, item)| item.next_retry_ms() <= now)
                    .map(|(index, item)| (index, item.clone()))
            });
            let Some((index, item)) = next else {
                return self
                    .doc
                    .read(|state| state.items.iter().map(TelemetryItem::next_retry_ms).min());
            };
            let retryable_failure = match item {
                TelemetryItem::History { local_id, body, .. } => {
                    self.send_queued_history(local_id, body).await
                }
                TelemetryItem::Listened {
                    history_id,
                    listened_ms,
                    ..
                } => self.send_queued_listened(history_id, listened_ms).await,
                TelemetryItem::Event { body, .. } => self.send_queued_event(index, body).await,
            };
            if retryable_failure {
                return self
                    .doc
                    .read(|state| state.items.iter().map(TelemetryItem::next_retry_ms).min());
            }
        }
    }

    async fn send_queued_history(&self, local_id: String, body: Value) -> bool {
        let result = self
            .api
            .call::<Option<HistoryRow>>(Call::post("/history").json(&body))
            .await;
        let now = now_ms();
        match result {
            Ok(row) => {
                let server_id = row.and_then(|row| row.id);
                let mut attached_ms = None;
                self.doc.update(|state| {
                    if let Some(pos) = state.items.iter().position(|item| {
                        matches!(item, TelemetryItem::History { local_id: id, .. } if *id == local_id)
                    }) && let TelemetryItem::History { listened_ms, .. } = state.items.remove(pos)
                    {
                        attached_ms = listened_ms;
                    }
                });
                if let Some(id) = server_id {
                    self.remember_resolved(local_id, id.clone());
                    if let Some(ms) = attached_ms.filter(|ms| *ms > 0) {
                        let call = Call::post(format!("/history/{id}/listened"))
                            .json(&json!({ "listenedMs": ms }));
                        if let Err(error) = self.api.call::<IgnoredAny>(call).await
                            && is_retryable(&error)
                        {
                            self.enqueue_listened(id, ms);
                        }
                    }
                }
                false
            }
            Err(error) if is_retryable(&error) => {
                let retry_after = error.retry_after();
                self.doc.update(|state| {
                    if let Some(item) = state.items.iter_mut().find(|item| {
                        matches!(item, TelemetryItem::History { local_id: id, .. } if *id == local_id)
                    }) {
                        item.bump_attempt(now, retry_after);
                    }
                });
                true
            }
            Err(error) => {
                tracing::debug!("[Telemetry] dropping non-retryable history: {error}");
                self.doc.update(|state| {
                    state.items.retain(|item| {
                        !matches!(item, TelemetryItem::History { local_id: id, .. } if *id == local_id)
                    });
                });
                false
            }
        }
    }

    async fn send_queued_listened(&self, history_id: String, sent_ms: u64) -> bool {
        let call = Call::post(format!("/history/{history_id}/listened"))
            .json(&json!({ "listenedMs": sent_ms }));
        let result = self.api.call::<IgnoredAny>(call).await;
        let now = now_ms();
        match result {
            Ok(_) => {
                self.doc.update(|state| {
                    if let Some(pos) = state.items.iter().position(|item| {
                        matches!(item, TelemetryItem::Listened { history_id: id, .. } if *id == history_id)
                    }) {
                        let keep = matches!(
                            state.items.get(pos),
                            Some(TelemetryItem::Listened { listened_ms, .. }) if *listened_ms > sent_ms
                        );
                        if keep {
                            if let Some(TelemetryItem::Listened {
                                attempts,
                                next_retry_ms,
                                ..
                            }) = state.items.get_mut(pos)
                            {
                                *attempts = 0;
                                *next_retry_ms = now;
                            }
                        } else {
                            state.items.remove(pos);
                        }
                    }
                });
                false
            }
            Err(error) if is_retryable(&error) => {
                let retry_after = error.retry_after();
                self.doc.update(|state| {
                    if let Some(item) = state.items.iter_mut().find(|item| {
                        matches!(item, TelemetryItem::Listened { history_id: id, .. } if *id == history_id)
                    }) {
                        item.bump_attempt(now, retry_after);
                    }
                });
                true
            }
            Err(error) => {
                tracing::debug!("[Telemetry] dropping non-retryable listened: {error}");
                self.doc.update(|state| {
                    state.items.retain(|item| {
                        !matches!(item, TelemetryItem::Listened { history_id: id, .. } if *id == history_id)
                    });
                });
                false
            }
        }
    }

    async fn send_queued_event(&self, index: usize, body: Value) -> bool {
        let result = self
            .api
            .call::<IgnoredAny>(Call::post("/events").json(&body))
            .await;
        let now = now_ms();
        match result {
            Ok(_) => {
                self.doc.update(|state| {
                    if let Some(pos) = find_event(&state.items, index, &body) {
                        state.items.remove(pos);
                    }
                });
                false
            }
            Err(error) if is_retryable(&error) => {
                let retry_after = error.retry_after();
                self.doc.update(|state| {
                    if let Some(pos) = find_event(&state.items, index, &body)
                        && let Some(item) = state.items.get_mut(pos)
                    {
                        item.bump_attempt(now, retry_after);
                    }
                });
                true
            }
            Err(error) => {
                tracing::debug!("[Telemetry] dropping non-retryable event: {error}");
                self.doc.update(|state| {
                    if let Some(pos) = find_event(&state.items, index, &body) {
                        state.items.remove(pos);
                    }
                });
                false
            }
        }
    }
}

pub(crate) fn is_retryable(error: &ApiError) -> bool {
    match error {
        ApiError::Net { .. } => true,
        ApiError::Status { status, .. } => {
            *status == 408 || *status == 429 || (500..600).contains(status)
        }
        ApiError::Decode(_) => false,
    }
}

pub(crate) async fn run(weak: PlayerWeak) {
    let Some(notify) = weak
        .upgrade()
        .map(|player| Arc::clone(&player.0.telemetry.notify))
    else {
        return;
    };
    loop {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let delay = {
            let Some(player) = weak.upgrade() else {
                return;
            };
            let next_at = player.0.telemetry.drain_due().await;
            next_at.map(|at| Duration::from_millis(at.saturating_sub(now_ms())))
        };
        if weak.upgrade().is_none() {
            return;
        }
        match delay {
            Some(wait) => {
                tokio::select! {
                    () = &mut notified => {}
                    () = tokio::time::sleep(wait) => {}
                }
            }
            None => {
                notified.await;
            }
        }
    }
}

fn find_event(items: &[TelemetryItem], index: usize, body: &Value) -> Option<usize> {
    if items
        .get(index)
        .is_some_and(|item| matches!(item, TelemetryItem::Event { body: b, .. } if b == body))
    {
        return Some(index);
    }
    items
        .iter()
        .position(|item| matches!(item, TelemetryItem::Event { body: b, .. } if b == body))
}

fn backoff_ms(attempts: u32, retry_after_secs: Option<u64>) -> u64 {
    let shift = attempts.saturating_sub(1).min(10);
    let exp = BASE_BACKOFF_MS
        .saturating_mul(1u64 << shift)
        .min(MAX_BACKOFF_MS);
    let header = retry_after_secs
        .map(|secs| secs.saturating_mul(1000).min(MAX_BACKOFF_MS))
        .unwrap_or(0);
    exp.max(header)
}

fn prune_and_cap(items: &mut Vec<TelemetryItem>, now: u64) {
    items.retain(|item| now.saturating_sub(item.created_at_ms()) <= TTL_MS);
    if items.len() > MAX_ENTRIES {
        let drop_count = items.len() - MAX_ENTRIES;
        items.drain(..drop_count);
    }
}

#[cfg(test)]
mod tests {
    use sc_api::ApiError;
    use sc_api::testing::{endpoints, net};
    use sc_store::Store;
    use serde_json::json;

    use super::*;
    use crate::clock::utc_rfc3339;

    #[test]
    fn utc_rfc3339_formats_epoch_leap_and_known_date() {
        assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00.000Z");
        // 2024-02-29T23:59:59.999Z -> 19782 days * 86400 + 86399 = 1709251199
        assert_eq!(utc_rfc3339(1_709_251_199_999), "2024-02-29T23:59:59.999Z");
        // 2026-12-15T12:34:56.789Z -> 20802 days * 86400 + 12*3600 + 34*60 + 56 = 1797338096
        assert_eq!(utc_rfc3339(1_797_338_096_789), "2026-12-15T12:34:56.789Z");
    }

    #[test]
    fn retryable_error_classification() {
        assert!(is_retryable(&ApiError::Status {
            status: 408,
            body: String::new(),
            retry_after: None,
        }));
        assert!(is_retryable(&ApiError::Status {
            status: 429,
            body: String::new(),
            retry_after: None,
        }));
        assert!(is_retryable(&ApiError::Status {
            status: 503,
            body: String::new(),
            retry_after: None,
        }));
        assert!(!is_retryable(&ApiError::Status {
            status: 400,
            body: String::new(),
            retry_after: None,
        }));
        assert!(!is_retryable(&ApiError::Status {
            status: 401,
            body: String::new(),
            retry_after: None,
        }));
        assert!(!is_retryable(&ApiError::Status {
            status: 422,
            body: String::new(),
            retry_after: None,
        }));
        assert!(!is_retryable(&ApiError::Decode("bad json".into())));
    }

    #[test]
    fn backoff_doubles_and_caps_at_fifteen_minutes() {
        assert_eq!(backoff_ms(1, None), 5_000);
        assert_eq!(backoff_ms(2, None), 10_000);
        assert_eq!(backoff_ms(3, None), 20_000);
        assert_eq!(backoff_ms(20, None), 900_000);
        assert_eq!(backoff_ms(1, Some(30)), 30_000);
        assert_eq!(backoff_ms(1, Some(3600)), 900_000);
    }

    #[test]
    fn prune_and_cap_drops_expired_and_oldest_over_limit() {
        let now = 20 * 24 * 60 * 60 * 1000_u64;
        let mut items = vec![TelemetryItem::Event {
            body: json!({ "n": "expired" }),
            created_at_ms: now - TTL_MS - 1,
            attempts: 1,
            next_retry_ms: now,
        }];
        for i in 0..=MAX_ENTRIES {
            items.push(TelemetryItem::Event {
                body: json!({ "n": i }),
                created_at_ms: now - 1000,
                attempts: 1,
                next_retry_ms: now,
            });
        }
        prune_and_cap(&mut items, now);
        assert_eq!(items.len(), MAX_ENTRIES);
        assert_eq!(
            items.first(),
            Some(&TelemetryItem::Event {
                body: json!({ "n": 1 }),
                created_at_ms: now - 1000,
                attempts: 1,
                next_retry_ms: now,
            })
        );
    }

    #[tokio::test]
    async fn queue_coalesces_listened_and_attaches_to_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
        let api = Api::new(
            net(dir.path()),
            endpoints(
                "http://127.0.0.1:1",
                "http://127.0.0.1:1",
                "http://127.0.0.1:1",
            ),
        );
        let queue = TelemetryQueue::open(&store, api).unwrap();
        queue.enqueue_history(
            "local-1".into(),
            json!({ "scTrackId": "soundcloud:tracks:1" }),
        );
        queue.attach_listened("local-1", 12_000);
        queue.attach_listened("local-1", 8_000);
        queue.enqueue_listened("h5".into(), 5_000);
        queue.enqueue_listened("h5".into(), 9_000);

        let items = queue.doc.read(|doc| doc.items.clone());
        assert_eq!(items.len(), 2);
        match &items[0] {
            TelemetryItem::History {
                local_id,
                listened_ms,
                ..
            } => {
                assert_eq!(local_id, "local-1");
                assert_eq!(*listened_ms, Some(12_000));
            }
            other => panic!("unexpected {other:?}"),
        }
        match &items[1] {
            TelemetryItem::Listened {
                history_id,
                listened_ms,
                ..
            } => {
                assert_eq!(history_id, "h5");
                assert_eq!(*listened_ms, 9_000);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
