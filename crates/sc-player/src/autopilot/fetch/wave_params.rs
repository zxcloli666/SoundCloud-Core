use std::collections::HashSet;

use sc_api::Call;

use crate::prefs::Prefs;
use crate::recommend::WavePreviewAsk;

pub(super) struct WaveParams {
    pub languages: Vec<String>,
    pub genres: Vec<String>,
    pub hide_listened: bool,
    pub hide_liked: bool,
    pub discovery: f32,
    pub popularity: f32,
    pub versions: String,
    pub anchor: String,
    pub seed_tracks: Vec<String>,
    pub seed_artists: Vec<String>,
}

impl WaveParams {
    pub(super) fn from_prefs(prefs: &Prefs) -> Self {
        Self {
            languages: prefs.soundwave_languages.clone(),
            genres: prefs.soundwave_genres.clone(),
            hide_listened: prefs.soundwave_hide_listened,
            hide_liked: prefs.soundwave_hide_liked,
            discovery: prefs.soundwave_discovery,
            popularity: prefs.soundwave_popularity,
            versions: effective_versions(&prefs.soundwave_versions, prefs.soundwave_no_remixes)
                .to_owned(),
            anchor: normalize_anchor(&prefs.soundwave_anchor).to_owned(),
            seed_tracks: prefs
                .soundwave_seed_tracks
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            seed_artists: prefs
                .soundwave_seed_artists
                .iter()
                .map(|item| item.id.clone())
                .collect(),
        }
    }

    pub(super) fn with_preview(ask: &WavePreviewAsk, prefs: &Prefs) -> Self {
        let mut params = Self::from_prefs(prefs);
        if let Some(languages) = &ask.languages {
            params.languages = languages.clone();
        }
        if let Some(genres) = &ask.genres {
            params.genres = genres.clone();
        }
        if let Some(hide_listened) = ask.hide_listened {
            params.hide_listened = hide_listened;
        }
        if let Some(hide_liked) = ask.hide_liked {
            params.hide_liked = hide_liked;
        }
        if let Some(discovery) = ask.discovery {
            params.discovery = discovery;
        }
        if let Some(popularity) = ask.popularity {
            params.popularity = popularity;
        }
        if let Some(versions) = &ask.versions {
            params.versions = normalize_versions(versions).to_owned();
        } else if let Some(no_remixes) = ask.no_remixes {
            params.versions = if no_remixes {
                "no_remixes".to_owned()
            } else {
                "all".to_owned()
            };
        }
        if let Some(anchor) = &ask.anchor {
            params.anchor = normalize_anchor(anchor).to_owned();
        }
        if let Some(seed_tracks) = &ask.seed_tracks {
            params.seed_tracks = seed_tracks.clone();
        }
        if let Some(seed_artists) = &ask.seed_artists {
            params.seed_artists = seed_artists.clone();
        }
        params
    }
}

pub(super) fn apply_wave_params(mut call: Call, params: &WaveParams) -> Call {
    if let Some(languages) = joined(&params.languages) {
        call = call.query("languages", languages);
    }
    if let Some(genres) = joined(&params.genres) {
        call = call.query("genres", genres);
    }
    let hide_listened = if params.hide_listened { "1" } else { "0" };
    let hide_liked = if params.hide_liked { "1" } else { "0" };
    call = call
        .query("hide_listened", hide_listened)
        .query("hide_liked", hide_liked);
    let discovery = clamp_unit(params.discovery);
    if (discovery - 0.5).abs() >= 0.01 {
        call = call.query("discovery", format!("{discovery:.2}"));
    }
    let popularity = clamp_unit(params.popularity);
    if (popularity - 0.5).abs() >= 0.01 {
        call = call.query("popularity", format!("{popularity:.2}"));
    }
    let versions = normalize_versions(&params.versions);
    if versions != "all" {
        call = call.query("versions", versions).query("no_remixes", "true");
    }
    let anchor = normalize_anchor(&params.anchor);
    if anchor != "library" {
        call = call.query("anchor", anchor);
    }
    if anchor == "custom" {
        if let Some(ids) = joined_ids(&params.seed_tracks) {
            call = call.query("seed_tracks", ids);
        }
        if let Some(ids) = joined_ids(&params.seed_artists) {
            call = call.query("seed_artists", ids);
        }
    }
    call
}

fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

fn normalize_versions(raw: &str) -> &'static str {
    match raw.trim() {
        "no_remixes" => "no_remixes",
        "originals" => "originals",
        _ => "all",
    }
}

fn effective_versions(raw: &str, no_remixes: bool) -> &'static str {
    let normalized = normalize_versions(raw);
    if normalized == "all" && no_remixes {
        "no_remixes"
    } else {
        normalized
    }
}

fn normalize_anchor(raw: &str) -> &'static str {
    match raw.trim() {
        "recent" => "recent",
        "custom" => "custom",
        _ => "library",
    }
}

fn joined(list: &[String]) -> Option<String> {
    let mut cleaned: Vec<String> = list
        .iter()
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    cleaned.sort();
    cleaned.dedup();
    Some(cleaned.join(","))
}

fn joined_ids(list: &[String]) -> Option<String> {
    let mut seen = HashSet::with_capacity(list.len());
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let id = item.trim();
        if !id.is_empty() && seen.insert(id.to_owned()) {
            out.push(id.to_owned());
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join(","))
    }
}
