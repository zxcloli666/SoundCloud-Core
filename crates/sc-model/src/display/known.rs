use std::collections::HashSet;

use super::fold::fold_name;
use super::split::{NamePart, split_names_with_offsets};
use crate::Track;

pub(super) struct KnownNames {
    pub strong: HashSet<String>,
    pub all: HashSet<String>,
    pub full: HashSet<String>,
}

impl KnownNames {
    fn add(&mut self, name: &str, is_strong: bool) {
        let full_key = fold_name(name);
        if !full_key.is_empty() {
            if is_strong {
                self.strong.insert(full_key.clone());
            }
            self.all.insert(full_key.clone());
            self.full.insert(full_key);
        }
        for part in split_names_with_offsets(name) {
            let key = fold_name(part.text);
            if key.is_empty() {
                continue;
            }
            if is_strong {
                self.strong.insert(key.clone());
            }
            self.all.insert(key);
        }
    }
}

pub(super) fn known_names(track: &Track) -> KnownNames {
    let mut known = KnownNames {
        strong: HashSet::new(),
        all: HashSet::new(),
        full: HashSet::new(),
    };
    if let Some(enrichment) = &track.enrichment {
        if let Some(primary) = &enrichment.primary_artist {
            known.add(&primary.name, true);
        }
        for participant in enrichment.participants.iter().flatten() {
            known.add(&participant.artist.name, true);
        }
    }
    known.add(track.user.username.trim(), false);
    known
}

pub(super) fn glue_known_adjacent(
    raw: &str,
    parts: &[NamePart<'_>],
    full: &HashSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let last = (parts.len() - 1).min(i + 3);
        let matched = (i + 1..=last)
            .rev()
            .find(|&j| full.contains(&fold_name(&raw[parts[i].start..parts[j].end])));
        match matched {
            Some(j) => {
                out.push(raw[parts[i].start..parts[j].end].to_string());
                i = j + 1;
            }
            None => {
                out.push(parts[i].text.to_string());
                i += 1;
            }
        }
    }
    out
}
