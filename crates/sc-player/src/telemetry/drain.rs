use std::sync::Arc;
use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use crate::clock::now_ms;
use crate::player::PlayerWeak;

use super::TelemetryQueue;
use super::items::{HistoryRow, TelemetryItem, is_retryable, prune_and_cap};

impl TelemetryQueue {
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
                let base_ms = self.base_backoff_ms();
                self.doc.update(|state| {
                    if let Some(item) = state.items.iter_mut().find(|item| {
                        matches!(item, TelemetryItem::History { local_id: id, .. } if *id == local_id)
                    }) {
                        item.bump_attempt(now, retry_after, base_ms);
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
                let base_ms = self.base_backoff_ms();
                self.doc.update(|state| {
                    if let Some(item) = state.items.iter_mut().find(|item| {
                        matches!(item, TelemetryItem::Listened { history_id: id, .. } if *id == history_id)
                    }) {
                        item.bump_attempt(now, retry_after, base_ms);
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
                let base_ms = self.base_backoff_ms();
                self.doc.update(|state| {
                    if let Some(pos) = find_event(&state.items, index, &body)
                        && let Some(item) = state.items.get_mut(pos)
                    {
                        item.bump_attempt(now, retry_after, base_ms);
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
