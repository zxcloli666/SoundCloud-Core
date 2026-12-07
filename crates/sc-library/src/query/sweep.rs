use tokio::time::Instant;

use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::query::Queries;

impl Library {
    pub fn sweep(&self) {
        let now = Instant::now();
        let dropped = {
            let mut queries = self.queries();
            let dead = self.dead_queries(&queries, now);
            let Queries { map, anchors } = &mut *queries;
            for key in &dead {
                if let Some(mut query) = map.remove(key) {
                    query.stop();
                }
                self.0.lists.remove(&key.id());
                anchors.remove(&key.id());
            }
            self.drop_sessions(|key| !dead.contains(key));
            dead.len()
        };
        let live = self.referenced();
        let entities = self.0.entities.sweep(&live);
        self.sweep_talk(now);
        self.marks().sweep(now, &live);
        lock(&self.0.resolved).sweep(now);
        if dropped + entities > 0 {
            tracing::debug!(dropped, entities, "[Library] swept idle lists");
        }
    }

    fn dead_queries(&self, queries: &Queries, now: Instant) -> Vec<ListKey> {
        let mut idle: Vec<(Instant, &ListKey)> = queries
            .map
            .values()
            .filter(|query| query.watchers == 0)
            .filter_map(|query| query.idle_since.map(|since| (since, &query.key)))
            .collect();
        idle.sort_by_key(|(since, _)| *since);
        let over = idle.len().saturating_sub(self.0.timing.idle_cap);
        idle.iter()
            .enumerate()
            .filter(|(at, (since, _))| *at < over || now.duration_since(*since) >= self.0.timing.gc)
            .map(|(_, (_, key))| (*key).clone())
            .collect()
    }

    pub(crate) fn clear_lists(&self) {
        let keys: Vec<ListKey> = {
            let mut queries = self.queries();
            queries.anchors.clear();
            queries
                .map
                .values_mut()
                .map(|query| {
                    query.forget();
                    query.invalid = false;
                    query.key.clone()
                })
                .collect()
        };
        for key in keys {
            self.publish(&key);
        }
    }

    pub(crate) fn watched(&self) -> Vec<ListKey> {
        self.queries()
            .map
            .values()
            .filter(|query| query.watchers > 0)
            .map(|query| query.key.clone())
            .collect()
    }
}
