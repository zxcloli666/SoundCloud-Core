use std::collections::HashSet;

use sc_api::Call;
use sc_settings::WaveSeedItem;

use crate::library::Library;

impl Library {
    pub(crate) fn taste_query(&self, call: Call, home: bool) -> Call {
        let taste = self.0.settings.read(|settings| {
            (
                joined(&settings.soundwave_languages),
                joined(&settings.soundwave_genres),
                settings.soundwave_hide_listened,
                settings.soundwave_hide_liked,
                settings.soundwave_no_remixes,
                settings.soundwave_discovery,
                settings.soundwave_popularity,
                settings.soundwave_versions.clone(),
                settings.soundwave_anchor.clone(),
                joined_seed_ids(&settings.soundwave_seed_tracks),
                joined_seed_ids(&settings.soundwave_seed_artists),
            )
        });
        let (
            languages,
            genres,
            hide_listened,
            hide_liked,
            no_remixes,
            discovery,
            popularity,
            versions,
            anchor,
            seed_tracks,
            seed_artists,
        ) = taste;
        let mut call = call;
        if home && !languages.is_empty() {
            call = call.query("languages", languages);
        }
        if home && !genres.is_empty() {
            call = call.query("genres", genres);
        }
        call = call
            .query("hide_listened", if hide_listened { "1" } else { "0" })
            .query("hide_liked", if hide_liked { "1" } else { "0" });
        if home {
            let discovery = clamp_unit(discovery);
            if (discovery - 0.5).abs() >= 0.01 {
                call = call.query("discovery", format!("{discovery:.2}"));
            }
            let popularity = clamp_unit(popularity);
            if (popularity - 0.5).abs() >= 0.01 {
                call = call.query("popularity", format!("{popularity:.2}"));
            }
        }
        let versions = effective_versions(&versions, no_remixes);
        if versions != "all" {
            call = call.query("versions", versions).query("no_remixes", "true");
        }
        if home {
            let anchor = normalize_anchor(&anchor);
            if anchor != "library" {
                call = call.query("anchor", anchor);
            }
            if anchor == "custom" {
                if !seed_tracks.is_empty() {
                    call = call.query("seed_tracks", seed_tracks);
                }
                if !seed_artists.is_empty() {
                    call = call.query("seed_artists", seed_artists);
                }
            }
        }
        call
    }
}

fn joined(values: &[String]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted.join(",")
}

fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

fn effective_versions(raw: &str, no_remixes: bool) -> &'static str {
    match raw.trim() {
        "no_remixes" => "no_remixes",
        "originals" => "originals",
        _ if no_remixes => "no_remixes",
        _ => "all",
    }
}

fn normalize_anchor(raw: &str) -> &'static str {
    match raw.trim() {
        "recent" => "recent",
        "custom" => "custom",
        _ => "library",
    }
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
