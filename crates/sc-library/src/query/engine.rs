use sc_api::Call;
use tokio::time::Instant;

use crate::keys::ListKey;
use crate::library::Library;
use crate::query::land::Job;
use crate::query::{Load, Query, Run};

impl Library {
    pub fn open(&self, key: ListKey) -> String {
        let key = key.normal();
        let mut hydrated_tracks = Vec::new();
        let load = {
            let mut queries = self.queries();
            let query = queries
                .map
                .entry(key.clone())
                .or_insert_with(|| Query::new(key.clone()));
            query.watchers += 1;
            query.idle_since = None;
            if key == ListKey::Likes && query.loaded_at.is_none() && query.items.is_empty() {
                let offline = self.0.cache.offline_liked_tracks();
                if !offline.is_empty() {
                    query.items = offline.iter().map(|track| track.urn.clone()).collect();
                    query.updated_at = self
                        .0
                        .cache
                        .offline_view()
                        .updated_at
                        .unwrap_or_else(crate::library::now_ms);
                    hydrated_tracks = offline;
                }
            }
            query.wants()
        };
        if !hydrated_tracks.is_empty() {
            let items: Vec<crate::items::Item> = hydrated_tracks
                .into_iter()
                .map(|track| {
                    let stored = self.0.entities.put_track(&track);
                    crate::items::Item::Track(Box::new(stored))
                })
                .collect();
            let page = crate::fetch::Page::of(items, None, None);
            self.seed(&ListKey::Likes, Load::More, &[page]);
        }
        match load {
            Some(load) => self.start(&key, load),
            None => {
                self.publish(&key);
                self.load_more_if_sorted(&key);
            }
        }
        self.arm(&key);
        key.family_key()
    }

    pub(crate) fn load_more_if_sorted(&self, key: &ListKey) {
        if self.sort_for(key) == sc_settings::TrackSort::Default {
            return;
        }
        let watched = self
            .queries()
            .map
            .get(key)
            .is_some_and(|query| query.watchers > 0);
        if watched {
            self.more(key);
        }
    }

    pub fn close(&self, key: &ListKey) {
        let mut queries = self.queries();
        let Some(query) = queries.map.get_mut(key) else {
            return;
        };
        query.watchers = query.watchers.saturating_sub(1);
        if query.watchers == 0 {
            query.idle_since = Some(Instant::now());
            query.stop_timers();
        }
    }

    pub fn more(&self, key: &ListKey) {
        let ready = self.queries().map.get(key).is_some_and(|query| {
            query.next.is_some() && query.run.is_none() && query.loaded_at.is_some()
        });
        if ready {
            self.start(key, Load::More);
        }
    }

    pub fn refresh_home_station(&self, station: crate::pages::ClusterId) -> bool {
        let load = if station == crate::pages::ClusterId::Wave {
            Load::RefreshWave
        } else {
            Load::RefreshStation(station)
        };
        self.try_start(&ListKey::HomeWave, load)
    }

    pub fn refresh_home_wave(&self) {
        self.start(&ListKey::HomeWave, Load::RefreshWave);
    }

    pub fn refresh(&self, key: &ListKey) {
        if self.queries().map.contains_key(key) {
            self.start(key, Load::Refresh);
        }
    }

    pub async fn clear_history(&self) -> bool {
        if let Err(error) = self.write(Call::delete("/history")).await {
            tracing::warn!("[Library] history clear failed: {error}");
            return false;
        }
        self.invalidate(|key| matches!(key, ListKey::History | ListKey::Stats { .. }));
        true
    }

    pub(crate) fn refresh_idle(&self, key: &ListKey) {
        let idle = self
            .queries()
            .map
            .get(key)
            .is_some_and(|query| query.run.is_none());
        if idle {
            self.start(key, Load::Refresh);
        }
    }

    pub(crate) fn recover(&self) {
        let stuck: Vec<ListKey> = self
            .queries()
            .map
            .values()
            .filter(|query| query.watchers > 0 && query.loaded_at.is_some() && query.stuck())
            .map(|query| query.key.clone())
            .collect();
        for key in stuck {
            self.start(&key, Load::Refresh);
        }
    }

    pub(crate) fn invalidate(&self, matches: impl Fn(&ListKey) -> bool) {
        let watched: Vec<ListKey> = {
            let mut queries = self.queries();
            queries
                .map
                .values_mut()
                .filter(|query| matches(&query.key))
                .filter_map(|query| {
                    query.invalid = true;
                    (query.watchers > 0).then(|| query.key.clone())
                })
                .collect()
        };
        for key in watched {
            self.start(&key, Load::Refresh);
        }
    }

    pub fn reset(&self, key: &ListKey) {
        let watched = {
            let mut queries = self.queries();
            let Some(query) = queries.map.get_mut(key) else {
                return;
            };
            query.forget();
            query.invalid = false;
            query.watchers > 0
        };
        if watched {
            self.start(key, Load::First);
            self.arm(key);
        } else {
            self.publish(key);
        }
    }

    pub(crate) fn patch_list(&self, key: &ListKey, change: impl FnOnce(&mut Query) -> bool) {
        let changed = {
            let mut queries = self.queries();
            queries
                .map
                .get_mut(key)
                .is_some_and(|query| query.loaded_at.is_some() && change(query))
        };
        if changed {
            self.publish(key);
        }
    }

    pub(crate) fn start(&self, key: &ListKey, load: Load) {
        self.try_start(key, load);
    }

    fn try_start(&self, key: &ListKey, load: Load) -> bool {
        if !self.0.auth.logged_in() {
            self.publish(key);
            return false;
        }
        let generation = self.generation();
        {
            let mut queries = self.queries();
            let Some(query) = queries.map.get_mut(key) else {
                return false;
            };
            let load = if query.loaded_at.is_none() {
                Load::First
            } else {
                load
            };
            if let Some(run) = &query.run {
                if run.load != Load::More || load == Load::More {
                    return false;
                }
                run.task.abort();
            }
            query.seq += 1;
            let job = Job {
                key: key.clone(),
                plan: query.plan.clone(),
                load,
                seq: query.seq,
                generation,
                next: query.next.clone(),
                pages: query.syncs.len(),
                started_at: std::time::Instant::now(),
            };
            let weak = self.weak();
            let task = self
                .0
                .runtime
                .spawn(async move { Library::run_weak(weak, job).await });
            query.run = Some(Run {
                load,
                task: task.abort_handle(),
            });
        }
        self.publish(key);
        true
    }
}
