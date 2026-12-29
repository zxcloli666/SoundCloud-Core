mod apply;
use apply::apply;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use sc_api::ApiError;
use sc_model::Track;

use crate::fetch::{Next, Page};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::{Inner, Library};
use crate::pages::PageData;
use crate::plans::Plan;
use crate::query::Load;
use crate::query::pull::list_error;
use crate::reactions::likes::snapshot_of;

pub(crate) const VIBE_POLLS: u32 = 6;

pub(crate) struct Job {
    pub key: ListKey,
    pub plan: Plan,
    pub load: Load,
    pub seq: u64,
    pub generation: u64,
    pub next: Option<Next>,
    pub pages: usize,
    pub started_at: std::time::Instant,
}

impl Library {
    pub(crate) async fn run_weak(weak: Weak<Inner>, job: Job) {
        let Some(result) = Self::pull_weak(&weak, &job).await else {
            return;
        };
        if let Some(inner) = weak.upgrade() {
            Library(inner).land(job, result);
        }
    }

    fn land(&self, job: Job, result: Result<Vec<Page>, ApiError>) {
        if job.generation != self.generation()
            || self
                .queries()
                .map
                .get(&job.key)
                .is_none_or(|query| query.seq != job.seq)
        {
            return;
        }
        if let Ok(pages) = &result {
            self.take_in(&job, pages);
        }

        {
            let mut queries = self.queries();
            let Some(query) = queries.map.get_mut(&job.key) else {
                return;
            };
            if query.seq != job.seq {
                return;
            }
            query.run = None;
            match result {
                Ok(pages) => {
                    apply(query, job.load, pages);
                    if crate::discovery::play::wave_context(&job.key).is_some()
                        && !matches!(job.load, Load::RefreshStation(_))
                        && let Some(PageData::Clusters { clusters, .. }) = &query.page
                    {
                        let cursor = clusters
                            .iter()
                            .find(|c| c.id == crate::pages::ClusterId::Wave)
                            .and_then(|c| c.cursor.clone())
                            .unwrap_or_default();
                        if job.load == Load::RefreshWave {
                            self.accept_home_refresh(&query.items, &cursor);
                        } else {
                            self.start_session(&job.key, &query.items, cursor);
                        }
                    }
                    if let ListKey::PlaylistTracks { urn } = &job.key
                        && job.load != Load::More
                        && query.next.is_none()
                    {
                        self.apply_playlist_tracks_guard(urn, job.started_at, &mut query.items);
                    }
                }
                Err(error) => {
                    tracing::warn!(list = %job.key.id(), "[Library] list load failed: {error}");
                    query.error = Some(list_error(&error, job.plan.search));
                }
            }
        }
        if job.key == ListKey::HomeWave && !matches!(job.load, Load::RefreshStation(_)) {
            self.wave_tick();
        }
        self.publish(&job.key);
        self.arm(&job.key);
        self.after_land(&job.key);
        self.0.landed.notify_waiters();
    }

    fn take_in(&self, job: &Job, pages: &[Page]) {
        let items = pages.iter().flat_map(|page| page.items.iter());
        let held: Vec<String> = {
            let held = self.held();
            items
                .clone()
                .filter_map(|item| match item {
                    Item::Track(track) if held.contains_key(&track.urn) => Some(track.urn.clone()),
                    _ => None,
                })
                .collect()
        };
        for item in items {
            match item {
                Item::Playlist(playlist) => self.put_playlist(playlist, job.started_at),
                Item::Track(track) => {
                    self.put_track(track, job.started_at);
                }
                Item::User(user) => self.put_user(user, job.started_at),
                other => self.0.entities.put(other),
            }
        }
        self.seed(&job.key, job.load, pages);
        if !held.is_empty() {
            self.refresh_player_copies(&held);
        }
    }

    pub(crate) fn refresh_player_copies(&self, urns: &[String]) {
        let player = &self.0.player;
        let copies: HashMap<String, Arc<Track>> = player
            .tracks()
            .into_iter()
            .chain(player.current())
            .map(|track| (track.urn.clone(), track))
            .collect();
        let fresh: Vec<Track> = urns
            .iter()
            .filter_map(|urn| {
                let entity = self.0.entities.track(urn)?;
                let copy = copies.get(urn)?;
                (**copy != entity).then_some(entity)
            })
            .collect();
        if !fresh.is_empty() {
            player.replace_tracks(fresh);
        }
    }

    fn after_land(&self, key: &ListKey) {
        self.load_more_if_sorted(key);
        if matches!(key, ListKey::Likes | ListKey::Superlikes) {
            self.note_list_fetch(key);
        }
        if *key != ListKey::Likes {
            return;
        }
        let (urns, complete, confirmed_empty) = {
            let queries = self.queries();
            let Some(query) = queries.map.get(key) else {
                return;
            };
            let (complete, empty) = snapshot_of(&query.syncs);
            let complete = complete && query.next.is_none();
            (query.items.clone(), complete, empty && complete)
        };
        let tracks: Vec<Track> = urns
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .collect();
        self.0
            .cache
            .offline_remember_liked(tracks, complete, confirmed_empty);
    }
}
