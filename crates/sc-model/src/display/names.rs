use std::collections::HashSet;

use super::fold::fold_name;
use crate::Track;

fn participant_names<'a>(track: &'a Track, role: &'a str) -> impl Iterator<Item = &'a str> {
    track
        .enrichment
        .iter()
        .flat_map(|enrichment| enrichment.participants.iter().flatten())
        .filter(move |p| p.role == role && !p.artist.name.is_empty())
        .map(|p| p.artist.name.as_str())
}

pub fn co_primary_names(track: &Track) -> Vec<String> {
    participant_names(track, "primary")
        .map(str::to_string)
        .collect()
}

pub fn featured_names(track: &Track) -> Vec<String> {
    participant_names(track, "featured")
        .map(str::to_string)
        .collect()
}

pub fn dedupe_by_fold(names: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names
        .into_iter()
        .filter(|name| {
            let key = fold_name(name);
            !key.is_empty() && seen.insert(key)
        })
        .collect()
}
