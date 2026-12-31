use std::collections::HashSet;

use crate::normalize::clean_tags;
use crate::types::Settings;

use super::{
    WAVE_CLUSTER_MAX, WAVE_DEFAULT_ALL, WAVE_DEFAULT_ANCHOR, WAVE_DEFAULT_HALF,
    WAVE_DEFAULT_VERSIONS, WAVE_PRESET_LIMIT, WAVE_PRESET_NAME_MAX, WAVE_SEED_LIMIT, WAVE_VIBE_MAX,
    WavePreset, WaveSeedItem,
};

pub fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        WAVE_DEFAULT_HALF
    }
}

pub fn clean_vibe(raw: &str) -> String {
    clean_collapsed(raw, WAVE_VIBE_MAX)
}

pub fn normalize_versions(raw: &str) -> &'static str {
    match raw.trim() {
        "no_remixes" => "no_remixes",
        "originals" => "originals",
        _ => WAVE_DEFAULT_VERSIONS,
    }
}

pub fn effective_versions(raw: &str, no_remixes: bool) -> &'static str {
    let normalized = normalize_versions(raw);
    if normalized == WAVE_DEFAULT_VERSIONS && no_remixes {
        "no_remixes"
    } else {
        normalized
    }
}

pub fn normalize_anchor(raw: &str) -> &'static str {
    match raw.trim() {
        "recent" => "recent",
        "custom" => "custom",
        _ => WAVE_DEFAULT_ANCHOR,
    }
}

pub fn normalize_era(raw: &str) -> &'static str {
    match raw.trim() {
        "new" => "new",
        "fresh" => "fresh",
        "classic" => "classic",
        _ => WAVE_DEFAULT_ALL,
    }
}

pub fn normalize_duration(raw: &str) -> &'static str {
    match raw.trim() {
        "short" => "short",
        "medium" => "medium",
        "long" => "long",
        _ => WAVE_DEFAULT_ALL,
    }
}

pub fn normalize_vocals(raw: &str) -> &'static str {
    match raw.trim() {
        "vocal" => "vocal",
        "instrumental" => "instrumental",
        _ => WAVE_DEFAULT_ALL,
    }
}

pub fn normalize_cluster(value: Option<u8>) -> Option<u8> {
    value.filter(|&cluster| cluster <= WAVE_CLUSTER_MAX)
}

pub(crate) fn normalize_wave(settings: &mut Settings) {
    settings.soundwave_languages = clean_tags(&settings.soundwave_languages);
    settings.soundwave_genres = clean_tags(&settings.soundwave_genres);
    settings.soundwave_discovery = clamp_unit(settings.soundwave_discovery);
    settings.soundwave_popularity = clamp_unit(settings.soundwave_popularity);
    settings.soundwave_versions = normalize_versions(&settings.soundwave_versions).to_owned();
    if settings.soundwave_versions != WAVE_DEFAULT_VERSIONS {
        settings.soundwave_no_remixes = true;
    } else if settings.soundwave_no_remixes {
        settings.soundwave_versions = "no_remixes".to_owned();
    }
    settings.soundwave_anchor = normalize_anchor(&settings.soundwave_anchor).to_owned();
    let (seed_tracks, seed_artists) = clean_seeds(
        std::mem::take(&mut settings.soundwave_seed_tracks),
        std::mem::take(&mut settings.soundwave_seed_artists),
    );
    settings.soundwave_seed_tracks = seed_tracks;
    settings.soundwave_seed_artists = seed_artists;
    settings.soundwave_vibe = clean_vibe(&settings.soundwave_vibe);
    settings.soundwave_energy = clamp_unit(settings.soundwave_energy);
    settings.soundwave_mood = clamp_unit(settings.soundwave_mood);
    settings.soundwave_focus = clamp_unit(settings.soundwave_focus);
    settings.soundwave_source_balance = clamp_unit(settings.soundwave_source_balance);
    settings.soundwave_era = normalize_era(&settings.soundwave_era).to_owned();
    settings.soundwave_duration = normalize_duration(&settings.soundwave_duration).to_owned();
    settings.soundwave_vocals = normalize_vocals(&settings.soundwave_vocals).to_owned();
    settings.soundwave_exclude_genres = clean_tags(&settings.soundwave_exclude_genres);
    settings.soundwave_exclude_languages = clean_tags(&settings.soundwave_exclude_languages);
    let (avoid_tracks, avoid_artists) = clean_seeds(
        std::mem::take(&mut settings.soundwave_avoid_tracks),
        std::mem::take(&mut settings.soundwave_avoid_artists),
    );
    settings.soundwave_avoid_tracks = avoid_tracks;
    settings.soundwave_avoid_artists = avoid_artists;
    settings.soundwave_cluster = normalize_cluster(settings.soundwave_cluster);
    settings.soundwave_active_preset = clean_active_preset(settings.soundwave_active_preset.take());
    settings.soundwave_presets = clean_presets(std::mem::take(&mut settings.soundwave_presets));
}

fn clean_seeds(
    tracks: Vec<WaveSeedItem>,
    artists: Vec<WaveSeedItem>,
) -> (Vec<WaveSeedItem>, Vec<WaveSeedItem>) {
    let mut remaining = WAVE_SEED_LIMIT;
    let cleaned_tracks = clean_seed_list(tracks, &mut remaining);
    let cleaned_artists = clean_seed_list(artists, &mut remaining);
    (cleaned_tracks, cleaned_artists)
}

fn clean_seed_list(items: Vec<WaveSeedItem>, remaining: &mut usize) -> Vec<WaveSeedItem> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len().min(*remaining));
    for item in items {
        if *remaining == 0 {
            break;
        }
        let id = item.id.trim().to_owned();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let artwork_url = item
            .artwork_url
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty());
        out.push(WaveSeedItem {
            id,
            title: item.title.trim().to_owned(),
            artist: item.artist.trim().to_owned(),
            artwork_url,
        });
        *remaining -= 1;
    }
    out
}

fn clean_active_preset(value: Option<String>) -> Option<String> {
    value
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
}

fn clean_presets(presets: Vec<WavePreset>) -> Vec<WavePreset> {
    let mut seen = HashSet::with_capacity(presets.len());
    let mut out = Vec::with_capacity(presets.len().min(WAVE_PRESET_LIMIT));
    for preset in presets {
        if out.len() >= WAVE_PRESET_LIMIT {
            break;
        }
        let id = preset.id.trim().to_owned();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let name = clean_collapsed(&preset.name, WAVE_PRESET_NAME_MAX);
        if name.is_empty() {
            continue;
        }
        let (seed_tracks, seed_artists) = clean_seeds(preset.seed_tracks, preset.seed_artists);
        let (avoid_tracks, avoid_artists) = clean_seeds(preset.avoid_tracks, preset.avoid_artists);
        out.push(WavePreset {
            id,
            name,
            discovery: clamp_unit(preset.discovery),
            popularity: clamp_unit(preset.popularity),
            versions: normalize_versions(&preset.versions).to_owned(),
            anchor: normalize_anchor(&preset.anchor).to_owned(),
            seed_tracks,
            seed_artists,
            languages: clean_tags(&preset.languages),
            genres: clean_tags(&preset.genres),
            hide_listened: preset.hide_listened,
            hide_liked: preset.hide_liked,
            vibe: clean_vibe(&preset.vibe),
            energy: clamp_unit(preset.energy),
            mood: clamp_unit(preset.mood),
            focus: clamp_unit(preset.focus),
            source_balance: clamp_unit(preset.source_balance),
            era: normalize_era(&preset.era).to_owned(),
            duration: normalize_duration(&preset.duration).to_owned(),
            vocals: normalize_vocals(&preset.vocals).to_owned(),
            exclude_genres: clean_tags(&preset.exclude_genres),
            exclude_languages: clean_tags(&preset.exclude_languages),
            avoid_tracks,
            avoid_artists,
            cluster: normalize_cluster(preset.cluster),
        });
    }
    out
}

fn clean_collapsed(raw: &str, max_chars: usize) -> String {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}
