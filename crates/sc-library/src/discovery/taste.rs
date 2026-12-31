use std::collections::HashSet;

use sc_api::Call;
use sc_settings::wave::{
    clamp_unit, clean_vibe, effective_versions, normalize_anchor, normalize_cluster,
    normalize_duration, normalize_era, normalize_vocals,
};
use sc_settings::{Settings, WaveSeedItem};

use crate::library::Library;

struct TasteSnapshot {
    languages: String,
    genres: String,
    hide_listened: bool,
    hide_liked: bool,
    no_remixes: bool,
    discovery: f32,
    popularity: f32,
    versions: String,
    anchor: String,
    seed_tracks: String,
    seed_artists: String,
    vibe: String,
    energy: f32,
    mood: f32,
    focus: f32,
    source_balance: f32,
    era: String,
    duration: String,
    vocals: String,
    exclude_genres: String,
    exclude_languages: String,
    avoid_tracks: String,
    avoid_artists: String,
    cluster: Option<u8>,
}

impl TasteSnapshot {
    fn from_settings(settings: &Settings) -> Self {
        Self {
            languages: joined(&settings.soundwave_languages),
            genres: joined(&settings.soundwave_genres),
            hide_listened: settings.soundwave_hide_listened,
            hide_liked: settings.soundwave_hide_liked,
            no_remixes: settings.soundwave_no_remixes,
            discovery: settings.soundwave_discovery,
            popularity: settings.soundwave_popularity,
            versions: settings.soundwave_versions.clone(),
            anchor: settings.soundwave_anchor.clone(),
            seed_tracks: joined_seed_ids(&settings.soundwave_seed_tracks),
            seed_artists: joined_seed_ids(&settings.soundwave_seed_artists),
            vibe: clean_vibe(&settings.soundwave_vibe),
            energy: settings.soundwave_energy,
            mood: settings.soundwave_mood,
            focus: settings.soundwave_focus,
            source_balance: settings.soundwave_source_balance,
            era: settings.soundwave_era.clone(),
            duration: settings.soundwave_duration.clone(),
            vocals: settings.soundwave_vocals.clone(),
            exclude_genres: joined(&settings.soundwave_exclude_genres),
            exclude_languages: joined(&settings.soundwave_exclude_languages),
            avoid_tracks: joined_seed_ids(&settings.soundwave_avoid_tracks),
            avoid_artists: joined_seed_ids(&settings.soundwave_avoid_artists),
            cluster: settings.soundwave_cluster,
        }
    }
}

impl Library {
    pub(crate) fn taste_query(&self, call: Call, home: bool) -> Call {
        let taste = self.0.settings.read(TasteSnapshot::from_settings);
        apply_taste_query(call, &taste, home)
    }
}

fn apply_taste_query(mut call: Call, taste: &TasteSnapshot, home: bool) -> Call {
    if home && !taste.languages.is_empty() {
        call = call.query("languages", &taste.languages);
    }
    if home && !taste.genres.is_empty() {
        call = call.query("genres", &taste.genres);
    }
    call = call
        .query("hide_listened", if taste.hide_listened { "1" } else { "0" })
        .query("hide_liked", if taste.hide_liked { "1" } else { "0" });
    if home {
        call = push_unit(call, "discovery", taste.discovery);
        call = push_unit(call, "popularity", taste.popularity);
    }
    let versions = effective_versions(&taste.versions, taste.no_remixes);
    if versions != "all" {
        call = call.query("versions", versions).query("no_remixes", "true");
    }
    if home {
        let anchor = normalize_anchor(&taste.anchor);
        if anchor != "library" {
            call = call.query("anchor", anchor);
        }
        if anchor == "custom" {
            if !taste.seed_tracks.is_empty() {
                call = call.query("seed_tracks", &taste.seed_tracks);
            }
            if !taste.seed_artists.is_empty() {
                call = call.query("seed_artists", &taste.seed_artists);
            }
        }
        if !taste.vibe.is_empty() {
            call = call.query("vibe", &taste.vibe);
        }
        call = push_unit(call, "energy", taste.energy);
        call = push_unit(call, "mood", taste.mood);
        call = push_unit(call, "focus", taste.focus);
        call = push_unit(call, "source_balance", taste.source_balance);
        let era = normalize_era(&taste.era);
        if era != "all" {
            call = call.query("era", era);
        }
        let duration = normalize_duration(&taste.duration);
        if duration != "all" {
            call = call.query("duration", duration);
        }
        let vocals = normalize_vocals(&taste.vocals);
        if vocals != "all" {
            call = call.query("vocals", vocals);
        }
        if !taste.exclude_genres.is_empty() {
            call = call.query("exclude_genres", &taste.exclude_genres);
        }
        if !taste.exclude_languages.is_empty() {
            call = call.query("exclude_languages", &taste.exclude_languages);
        }
        if !taste.avoid_tracks.is_empty() {
            call = call.query("avoid_tracks", &taste.avoid_tracks);
        }
        if !taste.avoid_artists.is_empty() {
            call = call.query("avoid_artists", &taste.avoid_artists);
        }
        if let Some(cluster) = normalize_cluster(taste.cluster) {
            call = call.query("cluster", cluster.to_string());
        }
    }
    call
}

fn push_unit(call: Call, key: &str, value: f32) -> Call {
    let clamped = clamp_unit(value);
    if (clamped - 0.5).abs() >= 0.01 {
        call.query(key, format!("{clamped:.2}"))
    } else {
        call
    }
}

fn joined(values: &[String]) -> String {
    let mut cleaned: Vec<String> = values
        .iter()
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect();
    cleaned.sort();
    cleaned.dedup();
    cleaned.join(",")
}

fn joined_seed_ids(items: &[WaveSeedItem]) -> String {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = item.id.trim();
        if !id.is_empty() && seen.insert(id.to_owned()) {
            out.push(id.to_owned());
        }
    }
    out.join(",")
}

#[cfg(test)]
#[path = "taste_tests.rs"]
mod tests;
