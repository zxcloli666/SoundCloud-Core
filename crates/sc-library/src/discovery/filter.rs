use sc_model::display::{display_title, track_display};
use sc_model::{Playlist, Track, UserProfile};

use crate::edits::pick::search_key;
use crate::items::HistoryEntry;
use crate::keys::{ItemKind, ListKey};
use crate::library::Library;

impl Library {
    pub fn filter(&self, key: &ListKey, query: &str) -> Vec<String> {
        self.filter_genres(key, query, &[])
    }

    pub fn filter_genres(&self, key: &ListKey, query: &str, genres: &[String]) -> Vec<String> {
        let terms = query_terms(query);
        let kind = key.plan().kind;
        let active_genres: Vec<&str> = genres
            .iter()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
            .collect();
        let mut items: Vec<String> = {
            let queries = self.queries();
            let Some(list) = queries.map.get(key) else {
                return Vec::new();
            };
            if terms.is_empty() && active_genres.is_empty() {
                list.items.clone()
            } else {
                list.items
                    .iter()
                    .filter(|id| {
                        (terms.is_empty() || self.item_matches(kind, id, &terms))
                            && (active_genres.is_empty()
                                || self.item_matches_genres(kind, id, &active_genres))
                    })
                    .cloned()
                    .collect()
            }
        };
        crate::sort::sort_urns(&mut items, self.sort_for(key), &self.0.entities);
        items
    }

    pub fn list_genres(&self, key: &ListKey) -> Vec<(String, usize)> {
        let kind = key.plan().kind;
        let ids: Vec<String> = self
            .queries()
            .map
            .get(key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        let mut counts: std::collections::HashMap<String, (String, usize)> =
            std::collections::HashMap::new();
        for id in ids {
            let raw = match kind {
                ItemKind::Track => self.0.entities.track(&id).and_then(|t| t.genre),
                ItemKind::Playlist => self.0.entities.playlist(&id).and_then(|p| p.genre),
                _ => None,
            };
            let Some(genre) = raw.map(|g| g.trim().to_owned()).filter(|g| !g.is_empty()) else {
                continue;
            };
            let lower = genre.to_lowercase();
            counts
                .entry(lower)
                .and_modify(|(_, count)| *count += 1)
                .or_insert((genre, 1));
        }
        let mut ranked: Vec<(String, usize)> = counts.into_values().collect();
        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        ranked
    }

    fn item_matches_genres(&self, kind: ItemKind, id: &str, genres: &[&str]) -> bool {
        match kind {
            ItemKind::Track => self
                .0
                .entities
                .track(id)
                .is_some_and(|track| genres_match_refs(track.genre.as_deref(), genres)),
            ItemKind::Playlist => self
                .0
                .entities
                .playlist(id)
                .is_some_and(|playlist| genres_match_refs(playlist.genre.as_deref(), genres)),
            _ => true,
        }
    }

    fn item_matches(&self, kind: ItemKind, id: &str, terms: &[String]) -> bool {
        match kind {
            ItemKind::Track => self
                .0
                .entities
                .track(id)
                .is_some_and(|track| track_matches(&track, terms)),
            ItemKind::Playlist => self
                .0
                .entities
                .playlist(id)
                .is_some_and(|playlist| playlist_matches(&playlist, terms)),
            ItemKind::User => self
                .0
                .entities
                .users
                .get(id)
                .is_some_and(|user| user_matches(&user, terms)),
            ItemKind::History => self
                .0
                .entities
                .history
                .get(id)
                .is_some_and(|entry| history_matches(&entry, terms)),
            _ => true,
        }
    }

    pub fn filter_genre(&self, key: &ListKey, genre: &str) -> Vec<String> {
        let trimmed = genre.trim();
        let mut items = self
            .queries()
            .map
            .get(key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        crate::sort::sort_urns(&mut items, self.sort_for(key), &self.0.entities);
        if trimmed.is_empty() {
            return items;
        }
        let kind = key.plan().kind;
        items
            .into_iter()
            .filter(|id| match kind {
                ItemKind::Track => self
                    .0
                    .entities
                    .track(id)
                    .is_some_and(|track| genre_matches(track.genre.as_deref(), trimmed)),
                ItemKind::Playlist => self
                    .0
                    .entities
                    .playlist(id)
                    .is_some_and(|playlist| genre_matches(playlist.genre.as_deref(), trimmed)),
                _ => true,
            })
            .collect()
    }
}

pub fn query_terms(query: &str) -> Vec<String> {
    let key = search_key(query);
    if key.is_empty() {
        return Vec::new();
    }
    key.split(' ').map(str::to_owned).collect()
}

pub fn matches_terms(terms: &[String], fields: &[&str]) -> bool {
    if terms.is_empty() {
        return true;
    }
    if terms.len() <= 64 {
        let mut pending = (1u64 << terms.len()) - 1;
        for field in fields {
            if field.is_empty() {
                continue;
            }
            let key = search_key(field);
            if key.is_empty() {
                continue;
            }
            for (index, term) in terms.iter().enumerate() {
                let bit = 1u64 << index;
                if (pending & bit) != 0 && key.contains(term.as_str()) {
                    pending &= !bit;
                }
            }
            if pending == 0 {
                return true;
            }
        }
        return false;
    }
    let mut keys = Vec::new();
    for field in fields {
        if !field.is_empty() {
            let key = search_key(field);
            if !key.is_empty() {
                keys.push(key);
            }
        }
    }
    terms
        .iter()
        .all(|term| keys.iter().any(|key| key.contains(term.as_str())))
}

pub fn genre_matches(value: Option<&str>, genre: &str) -> bool {
    let want = genre.trim();
    if want.is_empty() {
        return true;
    }
    value
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case(want) || v.to_lowercase() == want.to_lowercase())
}

pub fn genres_match(value: Option<&str>, genres: &[String]) -> bool {
    let refs: Vec<&str> = genres
        .iter()
        .map(|g| g.trim())
        .filter(|g| !g.is_empty())
        .collect();
    genres_match_refs(value, &refs)
}

fn genres_match_refs(value: Option<&str>, genres: &[&str]) -> bool {
    if genres.is_empty() {
        return true;
    }
    genres.iter().any(|want| genre_matches(value, want))
}

pub fn track_matches(track: &Track, terms: &[String]) -> bool {
    let title = display_title(track);
    let artists = track_display(track).artist_line;
    let primary = track
        .enrichment
        .as_ref()
        .and_then(|enrichment| enrichment.primary_artist.as_ref())
        .map(|artist| artist.name.as_str())
        .unwrap_or_default();
    let fields = [
        track.title.as_str(),
        title.as_str(),
        artists.as_str(),
        primary,
        track.user.username.as_str(),
    ];
    matches_terms(terms, &fields)
}

pub fn playlist_matches(playlist: &Playlist, terms: &[String]) -> bool {
    let genre = playlist.genre.as_deref().unwrap_or_default();
    let fields = [
        playlist.title.as_str(),
        playlist.user.username.as_str(),
        genre,
    ];
    matches_terms(terms, &fields)
}

pub fn user_matches(user: &UserProfile, terms: &[String]) -> bool {
    let full = user.full_name.as_deref().unwrap_or_default();
    let fields = [user.user.username.as_str(), full];
    matches_terms(terms, &fields)
}

pub fn history_matches(entry: &HistoryEntry, terms: &[String]) -> bool {
    let fields = [entry.title.as_str(), entry.artist_name.as_str()];
    matches_terms(terms, &fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_query_term_must_be_in_the_fields() {
        let terms = query_terms("  Café  noir ");
        assert_eq!(terms, vec!["cafe", "noir"]);
        assert!(matches_terms(&terms, &["Le CAFÉ", "Noir Désir"]));
        assert!(!matches_terms(&terms, &["Le café"]));
        assert!(matches_terms(&[], &["anything"]));
    }

    #[test]
    fn genre_match_trims_and_compares_exact() {
        assert!(genre_matches(Some(" Synthwave "), "Synthwave"));
        assert!(!genre_matches(Some("Ambient"), "Synthwave"));
        assert!(!genre_matches(None, "Synthwave"));
        assert!(genre_matches(None, ""));
    }

    #[test]
    fn likes_plan_uses_pages_of_200() {
        assert_eq!(
            ListKey::Likes.plan().paging,
            crate::plans::Paging::Pages(200)
        );
    }

    #[test]
    fn multi_word_query_matches_across_separate_fields() {
        let terms = query_terms("alpha track 2");
        assert!(matches_terms(&terms, &["Track 2", "", "Alpha"]));
        assert!(!matches_terms(&terms, &["Track 3", "Alpha"]));
    }
}
