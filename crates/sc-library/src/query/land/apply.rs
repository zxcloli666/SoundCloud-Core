use std::cmp::Reverse;
use std::collections::HashSet;

use tokio::time::Instant;

use super::VIBE_POLLS;
use crate::fetch::Page;
use crate::items::Item;
use crate::library::{Library, now_ms};
use crate::pages::PageData;
use crate::query::{Load, Query};

pub(super) fn apply(query: &mut Query, load: Load, pages: Vec<Page>) {
    if let Load::RefreshStation(station) = load {
        if let Some(current) = &mut query.page {
            for fresh in pages.into_iter().filter_map(|page| page.doc) {
                let _ = Library::merge_station(current, fresh, station);
            }
        }
        query.updated_at = now_ms();
        query.error = None;
        query.loads += 1;
        return;
    }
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
