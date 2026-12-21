use std::collections::HashMap;

use sc_model::Track;
use serde::Serialize;
use ts_rs::TS;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::keys::ListKey;
use crate::library::Library;

const DURATION_TOLERANCE_MS: i64 = 3000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct DuplicateCopy {
    pub index: usize,
    pub urn: String,
    pub same_track: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct DuplicateGroup {
    pub keep: String,
    pub copies: Vec<DuplicateCopy>,
}

impl Library {
    pub fn playlist_duplicates(&self, playlist: &str) -> Vec<DuplicateGroup> {
        let key = ListKey::PlaylistTracks {
            urn: playlist.to_string(),
        };
        let items = self.list_items(&key).unwrap_or_default();
        let tracks: Vec<Track> = items
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .collect();
        if tracks.len() != items.len() {
            return Vec::new();
        }
        find_duplicates(&tracks)
    }
}

pub fn find_duplicates(tracks: &[Track]) -> Vec<DuplicateGroup> {
    let mut groups: Vec<(DuplicateGroup, u32)> = Vec::new();
    let mut by_urn: HashMap<&str, usize> = HashMap::new();
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, track) in tracks.iter().enumerate() {
        if let Some(&group) = by_urn.get(track.urn.as_str()) {
            groups[group].0.copies.push(copy(index, track, true));
            continue;
        }
        let key = title_key(track);
        let similar = by_title.get(&key).and_then(|known| {
            known.iter().copied().find(|group| {
                (i64::from(groups[*group].1) - i64::from(track.duration)).abs()
                    <= DURATION_TOLERANCE_MS
            })
        });
        if let Some(group) = similar {
            groups[group].0.copies.push(copy(index, track, false));
            continue;
        }
        let group = groups.len();
        groups.push((
            DuplicateGroup {
                keep: track.urn.clone(),
                copies: Vec::new(),
            },
            track.duration,
        ));
        by_urn.insert(&track.urn, group);
        if !key.is_empty() {
            by_title.entry(key).or_default().push(group);
        }
    }
    groups
        .into_iter()
        .map(|(group, _)| group)
        .filter(|group| !group.copies.is_empty())
        .collect()
}

fn copy(index: usize, track: &Track, same_track: bool) -> DuplicateCopy {
    DuplicateCopy {
        index,
        urn: track.urn.clone(),
        same_track,
    }
}

fn title_key(track: &Track) -> String {
    let title = normalize(&track.title);
    if title.is_empty() {
        return title;
    }
    format!("{title}|{}", normalize(&track.user.username))
}

fn normalize(text: &str) -> String {
    let folded: String = text
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn track(urn: &str, title: &str, artist: &str, duration: u32) -> Track {
        serde_json::from_value(json!({
            "id": 1,
            "urn": urn,
            "title": title,
            "duration": duration,
            "user": { "id": 2, "urn": "soundcloud:users:2", "username": artist },
        }))
        .unwrap()
    }

    #[test]
    fn the_same_track_and_a_reupload_are_copies_of_the_first() {
        let tracks = [
            track("t1", "Café  Nights!", "Mira", 200_000),
            track("t2", "Other", "Mira", 100_000),
            track("t1", "Café Nights", "Mira", 200_000),
            track("t3", "cafe nights", "MIRA", 202_500),
            track("t4", "Cafe Nights", "Mira", 260_000),
        ];
        let groups = find_duplicates(&tracks);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].keep, "t1");
        assert_eq!(
            groups[0].copies,
            vec![
                DuplicateCopy {
                    index: 2,
                    urn: "t1".into(),
                    same_track: true
                },
                DuplicateCopy {
                    index: 3,
                    urn: "t3".into(),
                    same_track: false
                },
            ]
        );
    }

    #[test]
    fn a_title_of_only_symbols_never_matches_by_name() {
        let tracks = [track("a", "!!!", "x", 1000), track("b", "???", "x", 1000)];
        assert!(find_duplicates(&tracks).is_empty());
    }
}
