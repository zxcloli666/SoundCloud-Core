use std::time::Duration;

use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::collection::CollectionSync;
use crate::fetch;
use crate::keys::ListKey;
use crate::library::{Library, now_ms};
use crate::pages::PageData;
use crate::query::publish::PARTIAL_REFETCH_LIMIT;
use crate::view::Delivery;

const STALLED_REFETCH_LIMIT: u32 = 12;
const STALLED_PROBE_LIMIT: u32 = 12;
const UNAVAILABLE_SLACK_MS: u64 = 10_000;

impl Library {
    pub(crate) fn arm(&self, key: &ListKey) {
        let timing = self.0.timing.clone();
        let mut queries = self.queries();
        let Some(query) = queries.map.get_mut(key) else {
            return;
        };
        query.stop_timers();
        if query.watchers == 0 || query.loaded_at.is_none() {
            return;
        }
        if let Some(PageData::Vibe {
            preparing: true,
            slow: false,
            ..
        }) = &query.page
        {
            query.timer = Some(self.later(timing.vibe_poll, refetch(key)));
            return;
        }
        let Some(head) = query.head().cloned() else {
            return;
        };
        if query.plan.popular {
            if !query.partial || query.loads >= PARTIAL_REFETCH_LIMIT + STALLED_REFETCH_LIMIT {
                return;
            }
            let wait = if query.loads < PARTIAL_REFETCH_LIMIT {
                timing.partial_refetch
            } else {
                timing.stalled_refetch
            };
            query.timer = Some(self.later(wait, refetch(key)));
            return;
        }
        let now = now_ms();
        if head.waiting() {
            let has_items = !query.items.is_empty();
            query.probe = Some(self.probe(key.clone(), head.clone(), has_items));
            if let Some(from) = head.stalled_from().filter(|from| *from > now) {
                let key = key.clone();
                let wait = Duration::from_millis(from - now);
                query.timer = Some(self.later(wait, move |library| library.publish(&key)));
            }
        } else if head.delivery() == Some(Delivery::Sending) {
            query.probe = Some(self.deliver(key.clone(), head.pending_operations));
        } else if head.error_code.as_deref() == Some("unavailable") && head.retry_after_ms() > 0 {
            let at = query.updated_at + head.retry_after_ms() + UNAVAILABLE_SLACK_MS;
            let wait = Duration::from_millis(at.saturating_sub(now));
            query.timer = Some(self.later(wait, refetch(key)));
        }
    }

    fn probe(&self, key: ListKey, head: CollectionSync, has_items: bool) -> AbortHandle {
        let weak = self.weak();
        let generation = self.generation();
        let timing = self.0.timing.clone();
        let task = self.0.runtime.spawn(async move {
            let first = Duration::from_millis(head.retry_after_ms());
            let mut delay = first.clamp(timing.probe, timing.probe_max);
            let deadline = Instant::now() + timing.probe_budget;
            let mut stalled_probes = 0;
            loop {
                let late = Instant::now() + delay > deadline;
                if late {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    Library(inner).mark_stalled(&key);
                    if stalled_probes >= STALLED_PROBE_LIMIT {
                        return;
                    }
                    stalled_probes += 1;
                }
                tokio::time::sleep(if late { timing.probe_stalled } else { delay }).await;
                delay = delay.mul_f64(1.5).min(timing.probe_max);
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let library = Library(inner);
                if library.generation() != generation {
                    return;
                }
                let plan = key.plan();
                let Ok((latest, items)) = fetch::probe(&library.0.api, &plan).await else {
                    continue;
                };
                if latest.moved(&head) || items != has_items {
                    library.refresh_idle(&key);
                    return;
                }
            }
        });
        task.abort_handle()
    }

    fn deliver(&self, key: ListKey, pending: Option<u64>) -> AbortHandle {
        let weak = self.weak();
        let generation = self.generation();
        let timing = self.0.timing.clone();
        let task = self.0.runtime.spawn(async move {
            let deadline = Instant::now() + timing.delivery_budget;
            loop {
                tokio::time::sleep(timing.delivery_probe).await;
                if Instant::now() > deadline {
                    return;
                }
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let library = Library(inner);
                if library.generation() != generation {
                    return;
                }
                let Ok((latest, _)) = fetch::probe(&library.0.api, &key.plan()).await else {
                    continue;
                };
                if latest.pending_operations != pending {
                    library.refresh_idle(&key);
                    return;
                }
            }
        });
        task.abort_handle()
    }

    fn mark_stalled(&self, key: &ListKey) {
        let changed = {
            let mut queries = self.queries();
            queries.map.get_mut(key).is_some_and(|query| {
                let changed = !query.stalled;
                query.stalled = true;
                changed
            })
        };
        if changed {
            self.publish(key);
        }
    }
}

fn refetch(key: &ListKey) -> impl FnOnce(Library) + Send + 'static {
    let key = key.clone();
    move |library| library.refresh_idle(&key)
}
