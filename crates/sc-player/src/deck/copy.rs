use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Call;
use sc_model::display::{fold_name, strip_noise_tags, track_display};
use sc_model::{Access, Track};
use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use crate::player::{Player, lock};

const PREVIEW_MS: u32 = 30_000;
const DURATION_SLACK_MS: u32 = 3_000;
const SEARCH_LIMIT: usize = 20;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(8);
const FAILED_SEARCH_PAUSE: Duration = Duration::from_secs(60);
const JOINERS: [&str; 7] = ["feat", "ft", "x", "and", "with", "vs", "the"];

#[derive(Clone)]
enum Found {
    Copy(Arc<Track>),
    Nothing,
    Failed(Instant),
}

#[derive(Default)]
struct Book {
    found: HashMap<String, Found>,
    no_stream: HashSet<String>,
}

#[derive(Clone, Default)]
pub(crate) struct Copies(Arc<Mutex<Book>>);

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    collection: Vec<Value>,
}

impl Copies {
    fn known(&self, urn: &str) -> Option<Option<Arc<Track>>> {
        match lock(&self.0).found.get(urn)? {
            Found::Copy(copy) => Some(Some(copy.clone())),
            Found::Nothing => Some(None),
            Found::Failed(at) if at.elapsed() < FAILED_SEARCH_PAUSE => Some(None),
            Found::Failed(_) => None,
        }
    }

    pub(crate) fn may_use(&self, track: &Track, allowed: bool) -> bool {
        allowed && length(track) > PREVIEW_MS && !matches!(self.known(&track.urn), Some(None))
    }

    pub(crate) fn known_copy(&self, track: &Track, allowed: bool) -> Option<Arc<Track>> {
        if !allowed || !lock(&self.0).no_stream.contains(&track.urn) {
            return None;
        }
        self.known(&track.urn).flatten()
    }

    pub(crate) fn mark_no_stream(&self, urn: &str) {
        lock(&self.0).no_stream.insert(urn.to_owned());
    }

    pub(crate) fn drop_copy(&self, urn: &str) {
        lock(&self.0).found.insert(urn.to_owned(), Found::Nothing);
    }

    fn remember(&self, urn: &str, found: Found) {
        lock(&self.0).found.insert(urn.to_owned(), found);
    }

    pub(crate) async fn find(&self, player: &Player, track: &Track) -> Option<Arc<Track>> {
        if let Some(known) = self.known(&track.urn) {
            return known;
        }
        let display = track_display(track);
        let artist_name = display
            .artist_names
            .first()
            .cloned()
            .unwrap_or_else(|| track.user.username.clone());
        let title = fold_name(&display.title);
        let artist = fold_name(&artist_name);
        if title.is_empty() || artist.is_empty() {
            self.remember(&track.urn, Found::Nothing);
            return None;
        }
        let call = Call::get("/tracks")
            .query("limit", SEARCH_LIMIT)
            .query("page", 0)
            .query("q", format!("{artist_name} {}", display.title))
            .quiet()
            .timeout(SEARCH_TIMEOUT);
        let page: Page = match player.0.api.call(call).await {
            Ok(page) => page,
            Err(error) => {
                tracing::info!(urn = %track.urn, "[Deck] copy search failed: {error}");
                self.remember(&track.urn, Found::Failed(Instant::now()));
                return None;
            }
        };
        let mut credited: HashSet<String> = JOINERS.iter().map(|word| word.to_string()).collect();
        for name in &display.artist_names {
            credited.extend(fold_name(name).split(' ').map(str::to_owned));
        }
        let song = Song {
            title,
            artist,
            credited,
        };
        let candidates = page
            .collection
            .into_iter()
            .filter_map(|value| serde_json::from_value::<Track>(value).ok())
            .filter(|candidate| usable(player, candidate));
        let best = pick(track, &song, candidates).map(Arc::new);
        self.remember(&track.urn, best.clone().map_or(Found::Nothing, Found::Copy));
        best
    }
}

pub(crate) struct Song {
    pub title: String,
    pub artist: String,
    pub credited: HashSet<String>,
}

pub(crate) fn pick(
    track: &Track,
    song: &Song,
    candidates: impl Iterator<Item = Track>,
) -> Option<Track> {
    let gap = |candidate: &Track| length(candidate).abs_diff(length(track));
    let mut fitting: Vec<Track> = candidates
        .filter(|candidate| {
            candidate.urn != track.urn
                && !locked(candidate)
                && gap(candidate) <= DURATION_SLACK_MS
                && same_song(candidate, song)
        })
        .collect();
    fitting.sort_by(|a, b| {
        gap(a).cmp(&gap(b)).then(
            b.playback_count
                .unwrap_or(0)
                .cmp(&a.playback_count.unwrap_or(0)),
        )
    });
    fitting.into_iter().next()
}

pub(crate) fn same_song(candidate: &Track, song: &Song) -> bool {
    let name = format!(" {} ", fold_name(&strip_noise_tags(&candidate.title)));
    let needle = format!(" {} ", song.title);
    let Some(at) = name.find(&needle) else {
        return false;
    };
    let rest = format!("{} {}", &name[..at], &name[at + needle.len()..]);
    if !rest
        .split(' ')
        .all(|word| word.is_empty() || song.credited.contains(word))
    {
        return false;
    }
    let primary = candidate
        .enrichment
        .as_ref()
        .and_then(|enrichment| enrichment.primary_artist.as_ref())
        .map(|artist| artist.name.as_str())
        .unwrap_or_default();
    let byline = fold_name(&format!("{name} {} {primary}", candidate.user.username));
    format!(" {byline} ").contains(&format!(" {} ", song.artist))
}

fn usable(player: &Player, candidate: &Track) -> bool {
    !player.inputs().skips(candidate)
}

fn locked(track: &Track) -> bool {
    matches!(track.access, Some(Access::Preview | Access::Blocked))
        || matches!(track.policy.as_deref(), Some("SNIP" | "BLOCK"))
}

pub(crate) fn length(track: &Track) -> u32 {
    track.full_duration.unwrap_or(track.duration)
}
