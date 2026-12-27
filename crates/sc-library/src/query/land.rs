use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use sc_api::ApiError;
use sc_model::Track;
use tokio::time::Instant;

use crate::fetch::{Next, Page};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::{Inner, Library, now_ms};
use crate::pages::PageData;
use crate::plans::Plan;
use crate::query::pull::list_error;
use crate::query::{Load, Query};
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
        if job.generation != self.generation() {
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

fn apply(query: &mut Query, load: Load, pages: Vec<Page>) {
    if load != Load::More {
        query.items.clear();
        query.syncs.clear();
    }
    let mut seen: HashSet<String> = query.items.iter().cloned().collect();
    let mut fresh: Vec<(String, u64)> = Vec::new();
    for page in pages {
        query.next = page.next;
        query.total = page.total.or(query.total);
        query.syncs.push(page.sync);
        query.capped = page.capped;
        match (&mut query.page, page.doc) {
            (Some(PageData::Lyrics { lines }), Some(PageData::Lyrics { lines: fresh }))
                if load == Load::More =>
            {
                lines.extend(fresh);
            }
            (
                Some(PageData::Releases { heard, entries }),
                Some(PageData::Releases {
                    heard: fresh_heard,
                    entries: fresh_entries,
                }),
            ) if load == Load::More => {
                if !fresh_heard.is_empty() {
                    let mut seen_heard: HashSet<String> = heard.iter().cloned().collect();
                    for urn in fresh_heard {
                        if seen_heard.insert(urn.clone()) {
                            heard.push(urn);
                        }
                    }
                }
                let mut seen_keys: HashSet<String> =
                    entries.iter().map(|entry| entry.key().to_owned()).collect();
                for entry in fresh_entries {
                    if seen_keys.insert(entry.key().to_owned()) {
                        entries.push(entry);
                    }
                }
            }
            (
                _,
                Some(PageData::Vibe {
                    genres, preparing, ..
                }),
            ) => {
                query.polls = if preparing { query.polls + 1 } else { 0 };
                query.page = Some(PageData::Vibe {
                    genres,
                    preparing,
                    slow: preparing && query.polls > VIBE_POLLS,
                });
            }
            (_, Some(doc)) => query.page = Some(doc),
            (_, None) => {}
        }
        for item in page.items {
            if query.plan.timed && !timed(&item) {
                continue;
            }
            if fresh.is_empty() && query.items.is_empty() {
                query.kind = item.kind();
            }
            let rank = match &item {
                Item::Track(track) => u64::from(track.playback_count.unwrap_or_default()),
                Item::Comment(comment) => u64::from(comment.timestamp.unwrap_or_default()),
                _ => 0,
            };
            let id = item.id().to_string();
            if seen.insert(id.clone()) || query.plan.copies {
                fresh.push((id, rank));
            }
        }
    }
    if query.plan.popular {
        fresh.sort_by_key(|(_, rank)| Reverse(*rank));
    }
    if query.plan.timed {
        fresh.sort_by_key(|(_, rank)| *rank);
        query.next = None;
    }
    query.items.extend(fresh.into_iter().map(|(id, _)| id));
    query.partial = query
        .syncs
        .iter()
        .any(|sync| sync.as_ref().is_some_and(|sync| sync.partial()));
    query.loaded_at = Some(Instant::now());
    query.updated_at = now_ms();
    query.invalid = false;
    query.error = None;
    query.stalled = false;
    query.loads += 1;
}

fn timed(item: &Item) -> bool {
    match item {
        Item::Comment(comment) => comment.timestamp.is_some() && !comment.body.trim().is_empty(),
        _ => false,
    }
}
