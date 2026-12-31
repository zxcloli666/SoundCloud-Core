use std::collections::HashSet;

use sc_api::Call;
use sc_settings::wave::{
    clamp_unit, clean_vibe, normalize_anchor, normalize_cluster, normalize_duration, normalize_era,
    normalize_versions, normalize_vocals,
};

use super::WaveParams;

pub(in crate::autopilot::fetch) fn apply_wave_params(mut call: Call, params: &WaveParams) -> Call {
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
    call = push_unit(call, "discovery", params.discovery);
    call = push_unit(call, "popularity", params.popularity);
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
    let vibe = clean_vibe(&params.vibe);
    if !vibe.is_empty() {
        call = call.query("vibe", vibe);
    }
    call = push_unit(call, "energy", params.energy);
    call = push_unit(call, "mood", params.mood);
    call = push_unit(call, "focus", params.focus);
    call = push_unit(call, "source_balance", params.source_balance);
    let era = normalize_era(&params.era);
    if era != "all" {
        call = call.query("era", era);
    }
    let duration = normalize_duration(&params.duration);
    if duration != "all" {
        call = call.query("duration", duration);
    }
    let vocals = normalize_vocals(&params.vocals);
    if vocals != "all" {
        call = call.query("vocals", vocals);
    }
    if let Some(exclude_genres) = joined(&params.exclude_genres) {
        call = call.query("exclude_genres", exclude_genres);
    }
    if let Some(exclude_languages) = joined(&params.exclude_languages) {
        call = call.query("exclude_languages", exclude_languages);
    }
    if let Some(ids) = joined_ids(&params.avoid_tracks) {
        call = call.query("avoid_tracks", ids);
    }
    if let Some(ids) = joined_ids(&params.avoid_artists) {
        call = call.query("avoid_artists", ids);
    }
    if let Some(cluster) = normalize_cluster(params.cluster) {
        call = call.query("cluster", cluster.to_string());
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
