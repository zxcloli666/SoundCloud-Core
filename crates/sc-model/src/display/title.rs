use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::clean::{strip_noise_tags, strip_role_tags, strip_translit_parens};
use super::fold::fold_name;
use super::known::{glue_known_adjacent, known_names};
use super::names::{co_primary_names, dedupe_by_fold, featured_names};
use super::split::{TITLE_SEPARATORS, split_names_with_offsets};
use crate::Track;

const MAX_TITLE_ARTISTS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct TrackDisplay {
    pub title: String,
    pub artist_names: Vec<String>,
    pub artist_line: String,
    pub from_title_split: bool,
}

impl TrackDisplay {
    fn new(title: &str, artist_names: Vec<String>, from_title_split: bool) -> Self {
        TrackDisplay {
            title: title.to_string(),
            artist_line: artist_names.join(", "),
            artist_names,
            from_title_split,
        }
    }
}

pub fn track_display(track: &Track) -> TrackDisplay {
    let base = split_title_authors(track);
    let mut names = base.artist_names;
    names.extend(featured_names(track));
    TrackDisplay::new(&base.title, dedupe_by_fold(names), base.from_title_split)
}

pub fn display_title(track: &Track) -> String {
    track_display(track).title
}

fn split_title_authors(track: &Track) -> TrackDisplay {
    let cleaned = strip_translit_parens(&strip_noise_tags(&track.title)).to_string();
    let known = known_names(track);

    for sep in TITLE_SEPARATORS {
        let Some(idx) = cleaned.find(sep).filter(|&idx| idx > 0) else {
            continue;
        };
        let left = strip_role_tags(&cleaned[..idx]);
        let left = left.trim();
        let right = cleaned[idx + sep.len()..].trim();
        if right.is_empty() {
            continue;
        }
        let parts = split_names_with_offsets(left);
        if parts.is_empty() || parts.len() > MAX_TITLE_ARTISTS {
            continue;
        }
        let names = glue_known_adjacent(left, &parts, &known.full);
        let confirmed = names.iter().any(|n| known.strong.contains(&fold_name(n)))
            || names.iter().all(|n| known.all.contains(&fold_name(n)));
        if confirmed {
            return TrackDisplay::new(right, dedupe_by_fold(names), true);
        }
    }

    for sep in TITLE_SEPARATORS {
        let Some(idx) = cleaned.find(sep).filter(|&idx| idx > 0) else {
            continue;
        };
        let left = cleaned[..idx].trim();
        let right = strip_role_tags(&cleaned[idx + sep.len()..]);
        let right = right.trim();
        if left.is_empty() || right.is_empty() {
            continue;
        }
        let parts = split_names_with_offsets(right);
        if parts.is_empty() || parts.len() > MAX_TITLE_ARTISTS {
            continue;
        }
        let names = glue_known_adjacent(right, &parts, &known.full);
        if names.iter().all(|n| known.all.contains(&fold_name(n))) {
            return TrackDisplay::new(left, dedupe_by_fold(names), true);
        }
    }

    if let Some(idx) = cleaned.find('-').filter(|&idx| idx > 0)
        && idx + 1 < cleaned.len()
        && cleaned.as_bytes()[idx + 1] != b'-'
    {
        let left = cleaned[..idx].trim();
        let right = cleaned[idx + 1..].trim();
        if !left.is_empty() && !right.is_empty() && known.all.contains(&fold_name(left)) {
            return TrackDisplay::new(right, vec![left.to_string()], true);
        }
    }

    let primary = track
        .enrichment
        .as_ref()
        .and_then(|e| e.primary_artist.as_ref())
        .map(|a| a.name.as_str())
        .filter(|name| !name.is_empty());
    let uploader = track.user.username.trim();
    let names = match primary {
        Some(primary) => {
            let mut names = vec![primary.to_string()];
            names.extend(co_primary_names(track));
            names
        }
        None if !uploader.is_empty() => vec![uploader.to_string()],
        None => Vec::new(),
    };
    TrackDisplay::new(&cleaned, dedupe_by_fold(names), false)
}
