use std::cmp::Ordering;
use std::collections::HashSet;

use sc_i18n::Lang;

use crate::fs::file_name_of;
use crate::local::Local;
use crate::model::{artist_display, local_urn, normalize_id};
use crate::stored::{Stored, StoredTrack};
use crate::types::{LocalFilter, LocalSort, LocalViewState};

impl Local {
    pub(crate) fn set_query(&self, query: String) {
        let mut state = self.lock();
        if state.controls.query == query {
            return;
        }
        state.controls.query = query;
        self.sync_view_only(&mut state);
    }

    pub(crate) fn set_sort(&self, sort: LocalSort) {
        let mut state = self.lock();
        if state.controls.sort == sort {
            return;
        }
        state.controls.sort = sort;
        self.sync_view_only(&mut state);
    }

    pub(crate) fn set_filter(&self, filter: LocalFilter) {
        let mut state = self.lock();
        if state.controls.filter == filter {
            return;
        }
        state.controls.filter = filter;
        self.sync_view_only(&mut state);
    }

    pub(crate) fn open_playlist(&self, id: Option<String>) {
        let mut state = self.lock();
        let next = id.filter(|pid| state.stored.playlists.iter().any(|p| p.id == *pid));
        if state.controls.playlist_id == next {
            return;
        }
        state.controls.playlist_id = next;
        state.controls.selected_urns.clear();
        self.sync_view_only(&mut state);
    }

    pub(crate) fn set_selection(&self, ids: Vec<String>) {
        let mut state = self.lock();
        let mut seen = HashSet::new();
        let normalized: Vec<String> = ids
            .into_iter()
            .map(|raw| local_urn(normalize_id(&raw)))
            .filter(|urn| seen.insert(urn.clone()))
            .collect();
        state.controls.selected_urns = normalized;
        self.sync_view_only(&mut state);
    }

    pub(crate) fn toggle_selection(&self, id: String) {
        let mut state = self.lock();
        let urn = local_urn(normalize_id(&id));
        if let Some(pos) = state.controls.selected_urns.iter().position(|u| u == &urn) {
            state.controls.selected_urns.remove(pos);
        } else {
            state.controls.selected_urns.push(urn);
        }
        self.sync_view_only(&mut state);
    }

    pub(crate) fn clear_selection(&self) {
        let mut state = self.lock();
        if state.controls.selected_urns.is_empty() {
            return;
        }
        state.controls.selected_urns.clear();
        self.sync_view_only(&mut state);
    }
}

pub(crate) struct ViewControls {
    pub query: String,
    pub sort: LocalSort,
    pub filter: LocalFilter,
    pub playlist_id: Option<String>,
    pub selected_urns: Vec<String>,
}

impl Default for ViewControls {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: LocalSort::Custom,
            filter: LocalFilter::All,
            playlist_id: None,
            selected_urns: Vec::new(),
        }
    }
}

pub(crate) fn build_view_state(
    stored: &Stored,
    missing: &HashSet<String>,
    controls: &ViewControls,
    lang: Lang,
) -> LocalViewState {
    let playlist = controls
        .playlist_id
        .as_deref()
        .and_then(|id| stored.playlists.iter().find(|p| p.id == id));

    let source_ids: &[String] = match playlist {
        Some(pl) => &pl.track_ids,
        None => &stored.order,
    };

    let query_lower = controls.query.trim().to_lowercase();
    let mut rows: Vec<(usize, &StoredTrack, bool)> = source_ids
        .iter()
        .enumerate()
        .filter_map(|(pos, id)| {
            let track = stored.tracks.get(id)?;
            let is_missing = missing.contains(id);
            match controls.filter {
                LocalFilter::All => {}
                LocalFilter::Available if is_missing => return None,
                LocalFilter::Missing if !is_missing => return None,
                _ => {}
            }
            if !query_lower.is_empty() && !matches_query(track, &query_lower) {
                return None;
            }
            Some((pos, track, is_missing))
        })
        .collect();

    sort_rows(&mut rows, controls.sort, lang);

    let items: Vec<String> = rows
        .iter()
        .map(|(_, track, _)| local_urn(&track.id))
        .collect();
    let playable_urns: Vec<String> = rows
        .iter()
        .filter(|(_, _, is_missing)| !*is_missing)
        .map(|(_, track, _)| local_urn(&track.id))
        .collect();

    let visible: HashSet<&str> = items.iter().map(String::as_str).collect();
    let selected_urns: Vec<String> = controls
        .selected_urns
        .iter()
        .filter(|urn| visible.contains(urn.as_str()))
        .cloned()
        .collect();

    let sortable = controls.sort == LocalSort::Custom
        && query_lower.is_empty()
        && controls.filter == LocalFilter::All;

    LocalViewState {
        query: controls.query.clone(),
        sort: controls.sort,
        filter: controls.filter,
        playlist_id: playlist.map(|p| p.id.clone()),
        selected_urns,
        total: items.len(),
        items,
        playable_urns,
        sortable,
    }
}

fn matches_query(track: &StoredTrack, query: &str) -> bool {
    let file_name = file_name_of(&track.path);
    [
        Some(track.title.as_str()),
        track.artist.as_deref(),
        track.album.as_deref(),
        track.album_artist.as_deref(),
        Some(file_name.as_str()),
    ]
    .into_iter()
    .flatten()
    .any(|field| field.to_lowercase().contains(query))
}

fn sort_rows(rows: &mut [(usize, &StoredTrack, bool)], mode: LocalSort, lang: Lang) {
    match mode {
        LocalSort::Custom => {}
        LocalSort::Recent => rows.sort_by(|(pos_a, a, _), (pos_b, b, _)| {
            b.added_at.cmp(&a.added_at).then_with(|| pos_a.cmp(pos_b))
        }),
        LocalSort::Title => rows.sort_by(|(_, a, _), (_, b, _)| {
            cmp_text(&a.title, &b.title).then_with(|| a.id.cmp(&b.id))
        }),
        LocalSort::Artist => rows.sort_by(|(_, a, _), (_, b, _)| {
            cmp_text(&artist_display(a, lang), &artist_display(b, lang))
                .then_with(|| {
                    cmp_text(
                        a.album.as_deref().unwrap_or(""),
                        b.album.as_deref().unwrap_or(""),
                    )
                })
                .then_with(|| {
                    a.track_number
                        .unwrap_or(0)
                        .cmp(&b.track_number.unwrap_or(0))
                })
                .then_with(|| cmp_text(&a.title, &b.title))
                .then_with(|| a.id.cmp(&b.id))
        }),
        LocalSort::Duration => rows.sort_by(|(_, a, _), (_, b, _)| {
            b.duration_ms
                .unwrap_or(0)
                .cmp(&a.duration_ms.unwrap_or(0))
                .then_with(|| cmp_text(&a.title, &b.title))
                .then_with(|| a.id.cmp(&b.id))
        }),
        LocalSort::Size => rows.sort_by(|(_, a, _), (_, b, _)| {
            b.bytes
                .cmp(&a.bytes)
                .then_with(|| cmp_text(&a.title, &b.title))
                .then_with(|| a.id.cmp(&b.id))
        }),
    }
}

fn cmp_text(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}
