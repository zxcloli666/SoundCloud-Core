use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use sc_api::{ApiError, pacing};
use sc_model::Track;
use sc_net::NetKind;
use tokio::time::Instant;

use crate::fetch::{self, Next, Page};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::{Library, now_ms};
use crate::pages::PageData;
use crate::plans::{Paging, Plan};
use crate::query::{Load, Query};
use crate::reactions::likes::snapshot_of;
use crate::view::{ListError, Trouble};

const REFRESH_PENDING_RETRIES: u32 = 8;
const SEARCH_RETRY_MOST: u64 = 10;
pub(crate) const VIBE_POLLS: u32 = 6;

pub(crate) struct Job {
    pub key: ListKey,
    pub plan: Plan,
    pub load: Load,
    pub seq: u64,
    pub generation: u64,
    pub next: Option<Next>,
    pub pages: usize,
}

impl Library {
    pub(crate) async fn run(self, job: Job) {
        let result = self.pull(&job).await;
        self.land(job, result);
    }

    async fn pull(&self, job: &Job) -> Result<Vec<Page>, ApiError> {
        let (mut at, count) = match job.load {
            Load::More => (job.next.clone(), 1),
            Load::First => (None, job.plan.all.unwrap_or(1)),
            Load::Refresh => (None, job.plan.all.unwrap_or(job.pages.max(1))),
        };
        let mut pages = Vec::new();
        while pages.len() < count {
            let page = self.page(&job.key, &job.plan, at.as_ref()).await?;
            at = page.next.clone();
            pages.push(page);
            if at.is_none() {
                break;
            }
        }
        Ok(pages)
    }

    pub(crate) async fn page(
        &self,
        key: &ListKey,
        plan: &Plan,
        at: Option<&Next>,
    ) -> Result<Page, ApiError> {
        if matches!(
            plan.paging,
            Paging::Wave(_) | Paging::Seeds(_) | Paging::Own
        ) {
            return self.own_page(key, plan, at).await;
        }
        let mut failures = 0;
        loop {
            let error = match fetch::page(&self.0.api, key, plan, at).await {
                Ok(page) => return Ok(page),
                Err(error) => error,
            };
            let wait = if plan.search {
                search_retry(failures, &error)
            } else {
                retry_wait(failures, &error)
            };
            let Some(wait) = wait else {
                return Err(error);
            };
            failures += 1;
            tokio::time::sleep(wait).await;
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
                Ok(pages) => apply(query, job.load, pages),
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
            self.0.entities.put(item);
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

fn retry_wait(failures: u32, error: &ApiError) -> Option<Duration> {
    if error.refresh_pending() {
        let seconds = error.retry_after().unwrap_or(5).clamp(3, 30);
        return (failures < REFRESH_PENDING_RETRIES).then(|| Duration::from_secs(seconds));
    }
    let retryable = match error {
        ApiError::Net { .. } => true,
        ApiError::Status { status, .. } => *status >= 500 || *status == 408 || *status == 429,
        ApiError::Decode(_) => false,
    };
    (failures < 1 && retryable).then(|| pacing::retry_delay(failures, error, fastrand::f64()))
}

fn search_retry(failures: u32, error: &ApiError) -> Option<Duration> {
    let retryable = match error {
        ApiError::Status { status, .. } => *status == 503 && error.code().is_some(),
        ApiError::Net { kind, .. } => *kind != NetKind::Timeout,
        ApiError::Decode(_) => false,
    };
    let seconds = error.retry_after().unwrap_or(1).min(SEARCH_RETRY_MOST);
    (failures < 1 && retryable).then(|| Duration::from_secs(seconds))
}

pub(crate) fn list_error(error: &ApiError, search: bool) -> ListError {
    ListError {
        status: error.status(),
        code: error.code(),
        message: error.to_string(),
        trouble: search.then(|| trouble_of(error)),
    }
}

fn trouble_of(error: &ApiError) -> Trouble {
    match error {
        ApiError::Net { kind, .. } if *kind == NetKind::Timeout => Trouble::Timeout,
        ApiError::Net { .. } => Trouble::Offline,
        _ => match error.code().as_deref() {
            Some("search_timeout") => Trouble::Timeout,
            Some("search_busy") => Trouble::Busy,
            Some("soundcloud_search_unavailable") => Trouble::Soundcloud,
            Some("soundcloud_search_busy") => Trouble::ScBusy,
            Some("vibe_unavailable") => Trouble::Vibe,
            _ => Trouble::Failed,
        },
    }
}
