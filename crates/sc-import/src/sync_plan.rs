use std::collections::HashSet;

use crate::config::Timing;
use crate::source::ym_link::YmRef;
use crate::source::youtube_ref::YtRef;
use crate::source::{ExtTrack, Source, detect};
use crate::stored::StoredSyncEntry;
use crate::types::ImportRequest;

pub(crate) use crate::sync_tokens::{TokenProvider, token_provider};
pub use crate::sync_tokens::{
    needs_token, strip_token, sync_source_of, token_of, uses_ym, with_token,
};

pub const PLAYLIST_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSlot {
    pub urn: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppendStep {
    pub urn: Option<String>,
    pub title: String,
    pub urns: Vec<String>,
}

pub struct Ledger {
    pub added: Vec<String>,
    pub latest: Vec<String>,
    pub removed: Vec<String>,
}

pub fn syncable(request: &ImportRequest) -> bool {
    match request {
        ImportRequest::YmLikes { .. } | ImportRequest::YmPlaylist { .. } => true,
        ImportRequest::SpotifyLikes { .. }
        | ImportRequest::SpotifyPlaylist { .. }
        | ImportRequest::VkLikes { .. }
        | ImportRequest::VkPlaylist { .. }
        | ImportRequest::Text { .. } => false,
        ImportRequest::Link { url, .. } => match detect(url) {
            Some(Source::Spotify(source)) => source.kind == "playlist",
            Some(Source::YouTube(source)) => matches!(source, YtRef::Playlist(_)),
            Some(Source::Yandex(source)) => {
                matches!(source, YmRef::UserPlaylist { .. } | YmRef::Playlist { .. })
            }
            None => false,
        },
    }
}

pub fn key(track: &ExtTrack) -> String {
    let text = format!(
        "{}\u{1f}{}",
        track.artist.trim().to_lowercase(),
        track.title.trim().to_lowercase()
    );
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn fresh<'a>(tracks: &'a [ExtTrack], seen: &HashSet<String>) -> Vec<&'a ExtTrack> {
    let mut taken = HashSet::new();
    tracks
        .iter()
        .filter(|track| {
            let key = key(track);
            !seen.contains(&key) && taken.insert(key)
        })
        .collect()
}

pub fn reconcile(ledger: Ledger, current: &HashSet<String>) -> Ledger {
    let mut removed = ledger.removed;
    let mut known: HashSet<String> = removed.iter().cloned().collect();
    let mut added = Vec::new();
    for urn in ledger.added {
        if current.contains(&urn) {
            added.push(urn);
        } else if known.insert(urn.clone()) {
            removed.push(urn);
        }
    }
    for urn in ledger.latest {
        if current.contains(&urn) && !added.contains(&urn) {
            added.push(urn);
        }
    }
    Ledger {
        added,
        latest: Vec::new(),
        removed,
    }
}

pub fn appendable(
    matched: impl IntoIterator<Item = Option<String>>,
    ledger: &Ledger,
    current: &HashSet<String>,
) -> Vec<String> {
    let mut taken: HashSet<&str> = ledger.removed.iter().map(String::as_str).collect();
    taken.extend(current.iter().map(String::as_str));
    let mut out: Vec<String> = Vec::new();
    for urn in matched.into_iter().flatten() {
        if !taken.contains(urn.as_str()) && !out.contains(&urn) {
            out.push(urn);
        }
    }
    out
}

pub fn chunk_title(base: &str, index: usize) -> String {
    if index == 0 {
        base.to_string()
    } else {
        format!("{base} {}", index + 1)
    }
}

pub fn chunk_index_of(base: &str, title: &str) -> Option<usize> {
    if title == base {
        return Some(0);
    }
    let prefix = format!("{base} ");
    let suffix = title.strip_prefix(&prefix)?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parsed: usize = suffix.parse().ok()?;
    (parsed >= 2).then_some(parsed - 1)
}

pub fn plan_append(base: &str, chunks: &[ChunkSlot], urns: &[String]) -> Vec<AppendStep> {
    let mut steps = Vec::new();
    let mut next = 0;
    for (index, chunk) in chunks.iter().enumerate() {
        let room = PLAYLIST_LIMIT.saturating_sub(chunk.count);
        let end = urns.len().min(next + room);
        let part = &urns[next..end];
        next = end;
        if !part.is_empty() {
            steps.push(AppendStep {
                urn: Some(chunk.urn.clone()),
                title: chunk_title(base, index),
                urns: part.to_vec(),
            });
        }
    }
    let mut index = chunks.len();
    while next < urns.len() {
        let end = urns.len().min(next + PLAYLIST_LIMIT);
        steps.push(AppendStep {
            urn: None,
            title: chunk_title(base, index),
            urns: urns[next..end].to_vec(),
        });
        next = end;
        index += 1;
    }
    steps
}

pub fn backoff_ms(failures: u32, timing: &Timing) -> u64 {
    let start = timing.sync_backoff_start.as_millis() as u64;
    let max = timing.sync_interval.as_millis() as u64;
    let shift = failures.saturating_sub(1).min(20);
    let factor = 1u64 << shift;
    start.saturating_mul(factor).min(max)
}

pub fn next_due(entries: &[StoredSyncEntry], owner: &str, now_ms: u64) -> Option<String> {
    entries
        .iter()
        .filter(|entry| {
            entry.owner == owner
                && entry.enabled
                && !entry.error.is_some_and(|code| code.is_halting())
                && entry.next_at <= now_ms
        })
        .min_by_key(|entry| entry.next_at)
        .map(|entry| entry.id.clone())
}

pub fn clamp_next_at(
    entries: &mut [StoredSyncEntry],
    owner: &str,
    now_ms: u64,
    interval_ms: u64,
) -> bool {
    let latest = now_ms.saturating_add(interval_ms);
    let mut changed = false;
    for entry in entries.iter_mut().filter(|entry| entry.owner == owner) {
        if entry.next_at > latest {
            entry.next_at = latest;
            changed = true;
        }
    }
    changed
}
