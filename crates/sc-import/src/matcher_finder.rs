use std::collections::HashSet;

use sc_api::{Api, Call};
use sc_model::Track;
use serde::Deserialize;
use serde_json::Value;

use crate::failure::Failure;

const DETAILS_BATCH: usize = 100;
const FINDER_LIMIT: usize = 8;

#[derive(Deserialize, Default)]
#[serde(default)]
struct TracksPage {
    collection: Vec<Value>,
}

pub(crate) async fn fetch_tracks_by_urns(api: &Api, urns: &[String]) -> Vec<Track> {
    let mut seen = HashSet::new();
    let unique: Vec<&str> = urns
        .iter()
        .map(String::as_str)
        .filter(|urn| seen.insert(*urn))
        .collect();
    let mut out = Vec::new();
    for batch in unique.chunks(DETAILS_BATCH) {
        let call = Call::get("/tracks")
            .query("limit", batch.len())
            .query("page", 0)
            .query("ids", batch.join(","))
            .quiet();
        if let Ok(page) = api.call::<TracksPage>(call).await {
            for raw in page.collection {
                if let Ok(track) = serde_json::from_value::<Track>(raw) {
                    out.push(track);
                }
            }
        }
    }
    out
}

pub(crate) async fn find_tracks(api: &Api, query: &str) -> Result<Vec<Track>, Failure> {
    let trimmed = query.trim();
    if trimmed.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let call = Call::get("/search/db/tracks")
        .query("limit", FINDER_LIMIT)
        .query("page", 0)
        .query("q", trimmed)
        .quiet();
    let page = api
        .call::<TracksPage>(call)
        .await
        .map_err(|error| Failure::from_api(&error))?;
    Ok(page
        .collection
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<Track>(raw).ok())
        .collect())
}

pub fn finder_query(artist: &str, title: &str) -> String {
    let lead = split_lead_artist(artist);
    let bare = strip_brackets(title);
    let shown_title = if bare.is_empty() { title.trim() } else { &bare };
    format!("{lead} {shown_title}").trim().to_string()
}

fn split_lead_artist(artist: &str) -> &str {
    let lower = artist.to_lowercase();
    let mut cut = artist.len();
    for sep in [",", "&", " feat. ", " feat ", " ft. ", " ft ", " x "] {
        if let Some(pos) = lower.find(sep) {
            cut = cut.min(pos);
        }
    }
    artist[..cut].trim()
}

fn strip_brackets(title: &str) -> String {
    let mut out = String::new();
    let mut depth_paren = 0usize;
    let mut depth_square = 0usize;
    for ch in title.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' if depth_paren > 0 => depth_paren -= 1,
            '[' => depth_square += 1,
            ']' if depth_square > 0 => depth_square -= 1,
            _ if depth_paren == 0 && depth_square == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
