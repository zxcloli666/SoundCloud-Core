use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::normalize::clean_tags;

pub const WAVE_SEED_LIMIT: usize = 5;
pub const WAVE_PRESET_LIMIT: usize = 20;
pub const WAVE_PRESET_NAME_MAX: usize = 48;

pub(crate) const WAVE_DEFAULT_HALF: f32 = 0.5;
pub(crate) const WAVE_DEFAULT_VERSIONS: &str = "all";
pub(crate) const WAVE_DEFAULT_ANCHOR: &str = "library";

pub(crate) fn default_half() -> f32 {
    WAVE_DEFAULT_HALF
}

pub(crate) fn default_versions() -> String {
    WAVE_DEFAULT_VERSIONS.to_owned()
}

pub(crate) fn default_anchor() -> String {
    WAVE_DEFAULT_ANCHOR.to_owned()
}

pub(crate) fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct WaveSeedItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct WavePreset {
    pub id: String,
    pub name: String,
    #[serde(default = "default_half")]
    pub discovery: f32,
    #[serde(default = "default_half")]
    pub popularity: f32,
    #[serde(default = "default_versions")]
    pub versions: String,
    #[serde(default = "default_anchor")]
    pub anchor: String,
    #[serde(default)]
    pub seed_tracks: Vec<WaveSeedItem>,
    #[serde(default)]
    pub seed_artists: Vec<WaveSeedItem>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default = "default_true")]
    pub hide_listened: bool,
    #[serde(default)]
    pub hide_liked: bool,
}

pub(crate) fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        WAVE_DEFAULT_HALF
    }
}

pub(crate) fn normalize_versions(raw: &str) -> String {
    match raw.trim() {
        "no_remixes" => "no_remixes".to_owned(),
        "originals" => "originals".to_owned(),
        _ => WAVE_DEFAULT_VERSIONS.to_owned(),
    }
}

pub(crate) fn normalize_anchor(raw: &str) -> String {
    match raw.trim() {
        "recent" => "recent".to_owned(),
        "custom" => "custom".to_owned(),
        _ => WAVE_DEFAULT_ANCHOR.to_owned(),
    }
}

pub(crate) fn clean_seeds(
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

pub(crate) fn clean_active_preset(value: Option<String>) -> Option<String> {
    value
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
}

pub(crate) fn clean_presets(presets: Vec<WavePreset>) -> Vec<WavePreset> {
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
        let name = clean_wave_preset_name(&preset.name);
        if name.is_empty() {
            continue;
        }
        let (seed_tracks, seed_artists) = clean_seeds(preset.seed_tracks, preset.seed_artists);
        out.push(WavePreset {
            id,
            name,
            discovery: clamp_unit(preset.discovery),
            popularity: clamp_unit(preset.popularity),
            versions: normalize_versions(&preset.versions),
            anchor: normalize_anchor(&preset.anchor),
            seed_tracks,
            seed_artists,
            languages: clean_tags(&preset.languages),
            genres: clean_tags(&preset.genres),
            hide_listened: preset.hide_listened,
            hide_liked: preset.hide_liked,
        });
    }
    out
}

fn clean_wave_preset_name(raw: &str) -> String {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(WAVE_PRESET_NAME_MAX)
        .collect::<String>()
        .trim()
        .to_owned()
}
