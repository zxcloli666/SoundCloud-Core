mod clean;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub(crate) use clean::normalize_wave;
pub use clean::{
    clamp_unit, clean_vibe, effective_versions, normalize_anchor, normalize_cluster,
    normalize_duration, normalize_era, normalize_versions, normalize_vocals,
};

pub const WAVE_SEED_LIMIT: usize = 5;
pub const WAVE_PRESET_LIMIT: usize = 20;
pub const WAVE_PRESET_NAME_MAX: usize = 48;
pub const WAVE_VIBE_MAX: usize = 120;
pub const WAVE_CLUSTER_MAX: u8 = 3;

pub(crate) const WAVE_DEFAULT_HALF: f32 = 0.5;
pub(crate) const WAVE_DEFAULT_ALL: &str = "all";
pub(crate) const WAVE_DEFAULT_VERSIONS: &str = WAVE_DEFAULT_ALL;
pub(crate) const WAVE_DEFAULT_ANCHOR: &str = "library";

pub(crate) fn default_half() -> f32 {
    WAVE_DEFAULT_HALF
}

pub(crate) fn default_all() -> String {
    WAVE_DEFAULT_ALL.to_owned()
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
    #[serde(default)]
    pub vibe: String,
    #[serde(default = "default_half")]
    pub energy: f32,
    #[serde(default = "default_half")]
    pub mood: f32,
    #[serde(default = "default_half")]
    pub focus: f32,
    #[serde(default = "default_half")]
    pub source_balance: f32,
    #[serde(default = "default_all")]
    pub era: String,
    #[serde(default = "default_all")]
    pub duration: String,
    #[serde(default = "default_all")]
    pub vocals: String,
    #[serde(default)]
    pub exclude_genres: Vec<String>,
    #[serde(default)]
    pub exclude_languages: Vec<String>,
    #[serde(default)]
    pub avoid_tracks: Vec<WaveSeedItem>,
    #[serde(default)]
    pub avoid_artists: Vec<WaveSeedItem>,
    #[serde(default)]
    pub cluster: Option<u8>,
}
