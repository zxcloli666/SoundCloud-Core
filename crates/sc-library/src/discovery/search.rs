use sc_api::{ApiError, Call};
use sc_model::Track;
use sc_model::display::{display_title, track_display};
use sc_player::{WaveAsk, WaveSeed};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::discovery::tracks_of;
use crate::discovery::typing::Typed;
use crate::edits::pick::search_key;
use crate::fetch::{Next, Page};
use crate::keys::ListKey;
use crate::kinds::SearchMode;
use crate::library::{Library, lock};

pub const SEARCH_KEY: &str = "library.search";
pub(crate) const DOC_NAME: &str = "search";
pub(crate) const DOC_VERSION: u32 = 1;
const HISTORY: usize = 20;
const SEEDS: usize = 5;
const LINK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SearchView {
    #[default]
    Covers,
    Moments,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SearchLayout {
    #[default]
    Tiles,
    List,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchPrefs {
    pub mode: SearchMode,
    pub view: SearchView,
    pub layout: SearchLayout,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct SearchDoc {
    pub history: Vec<String>,
    pub prefs: SearchPrefs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct SearchState {
    pub history: Vec<String>,
    pub prefs: SearchPrefs,
    pub from: Option<String>,
    pub typed: Typed,
    pub discover: Typed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seeds {
    seeds: Vec<String>,
    cursors: Vec<Option<String>>,
    spent: Vec<bool>,
    turn: usize,
}

#[derive(Deserialize)]
struct Resolved {
    urn: String,
}

impl Library {
    pub fn remember_search(&self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.change_search(|doc| {
            doc.history.retain(|known| known != query);
            doc.history.insert(0, query.to_string());
            doc.history.truncate(HISTORY);
        });
    }

    pub fn forget_search(&self, query: &str) {
        self.change_search(|doc| doc.history.retain(|known| known != query));
    }

    pub fn clear_searches(&self) {
        self.change_search(|doc| doc.history.clear());
    }

    pub fn set_search_prefs(
        &self,
        mode: Option<SearchMode>,
        view: Option<SearchView>,
        layout: Option<SearchLayout>,
    ) {
        self.change_search(|doc| {
            doc.prefs.mode = mode.unwrap_or(doc.prefs.mode);
            doc.prefs.view = view.unwrap_or(doc.prefs.view);
            doc.prefs.layout = layout.unwrap_or(doc.prefs.layout);
        });
    }

    pub fn search_from(&self, urn: &str, moments: bool) {
        *lock(&self.0.search_from) = Some(urn.to_string());
        if moments {
            self.change_search(|doc| doc.prefs.view = SearchView::Moments);
        } else {
            self.publish_search();
        }
    }

    pub async fn resolve(&self, url: &str) -> Option<String> {
        if let Some(known) = lock(&self.0.resolved).get(url) {
            return Some(known.clone());
        }
        let call = Call::get("/resolve")
            .query("url", url)
            .quiet()
            .timeout(LINK_TIMEOUT);
        match self.0.api.call::<Resolved>(call).await {
            Ok(resolved) => {
                lock(&self.0.resolved).insert(url.to_string(), resolved.urn.clone());
                Some(resolved.urn)
            }
            Err(error) => {
                tracing::debug!("[Library] link did not resolve: {error}");
                None
            }
        }
    }

    pub fn filter(&self, key: &ListKey, query: &str) -> Vec<String> {
        let terms = query_terms(query);
        let mut items = self
            .queries()
            .map
            .get(key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        crate::sort::sort_urns(&mut items, self.sort_for(key), &self.0.entities);
        items
            .into_iter()
            .filter(|urn| {
                self.0
                    .entities
                    .track(urn)
                    .is_some_and(|track| track_matches(&track, &terms))
            })
            .collect()
    }

    fn change_search(&self, change: impl FnOnce(&mut SearchDoc)) {
        self.0.search.update(change);
        self.publish_search();
    }

    pub(crate) fn publish_search(&self) {
        let doc = self.0.search.get();
        let (typed, discover) = {
            let typing = lock(&self.0.typing);
            (typing.search.clone(), typing.discover.clone())
        };
        let state = SearchState {
            history: doc.history,
            prefs: doc.prefs,
            from: lock(&self.0.search_from).clone(),
            typed,
            discover,
        };
        if self.0.search_state.read(|known| *known != state) {
            self.0.search_state.set(state);
        }
    }

    pub(super) async fn seeds_page(
        &self,
        mode: SearchMode,
        q: &str,
        limit: usize,
        at: Option<&Next>,
    ) -> Result<Page, ApiError> {
        let mut seeds = match at {
            Some(Next::Seeds(seeds)) => (**seeds).clone(),
            _ => Seeds::new(self.found(mode, q).await?),
        };
        while let Some(at) = seeds.next() {
            let ask = WaveAsk {
                seed: WaveSeed::Track(seeds.seeds[at].clone()),
                cursor: seeds.cursors[at].clone(),
                limit,
                moments: true,
            };
            let batch = self.0.player.wave(ask).await;
            if !batch.cursor.is_empty() {
                seeds.cursors[at] = Some(batch.cursor.clone());
            }
            seeds.spent[at] = batch.tracks.is_empty() || batch.cursor.is_empty();
            if !batch.tracks.is_empty() {
                let next = seeds.left().then(|| Next::Seeds(Box::new(seeds)));
                return Ok(Page::of(tracks_of(batch.tracks), next, None));
            }
        }
        Ok(Page::of(Vec::new(), None, None))
    }

    async fn found(&self, mode: SearchMode, q: &str) -> Result<Vec<String>, ApiError> {
        let key = ListKey::SearchTracks {
            mode,
            q: q.to_string(),
            user: None,
        };
        let known = self
            .queries()
            .map
            .get(&key)
            .filter(|query| query.loaded_at.is_some())
            .map(|query| query.items.clone());
        let urns = match known {
            Some(urns) => urns,
            None => {
                let page = crate::fetch::page(&self.0.api, &key, &key.plan(), None).await?;
                page.items
                    .iter()
                    .map(|item| item.id().to_string())
                    .collect()
            }
        };
        Ok(urns.into_iter().take(SEEDS).collect())
    }
}

impl Seeds {
    fn new(seeds: Vec<String>) -> Self {
        let count = seeds.len();
        Self {
            seeds,
            cursors: vec![None; count],
            spent: vec![false; count],
            turn: 0,
        }
    }

    fn left(&self) -> bool {
        self.spent.iter().any(|spent| !spent)
    }

    fn next(&mut self) -> Option<usize> {
        if !self.left() {
            return None;
        }
        loop {
            let at = self.turn % self.seeds.len();
            self.turn += 1;
            if !self.spent[at] {
                return Some(at);
            }
        }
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
    let haystack = search_key(&fields.join(" "));
    terms.iter().all(|term| haystack.contains(term.as_str()))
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
    fn seeds_take_turns_and_skip_the_spent_ones() {
        let mut seeds = Seeds::new(vec!["a".into(), "b".into(), "c".into()]);
        assert_eq!(seeds.next(), Some(0));
        seeds.spent[1] = true;
        assert_eq!(seeds.next(), Some(2));
        assert_eq!(seeds.next(), Some(0));
        seeds.spent[0] = true;
        seeds.spent[2] = true;
        assert_eq!(seeds.next(), None);
        assert!(!seeds.left());
    }
}
