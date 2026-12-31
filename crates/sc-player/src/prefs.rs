use sc_app::Store;
use sc_settings::WaveSeedItem;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct Prefs {
    pub autoplay: bool,
    pub soundwave_languages: Vec<String>,
    pub soundwave_genres: Vec<String>,
    pub soundwave_hide_liked: bool,
    pub soundwave_hide_listened: bool,
    pub soundwave_no_remixes: bool,
    pub soundwave_discovery: f32,
    pub soundwave_popularity: f32,
    pub soundwave_versions: String,
    pub soundwave_anchor: String,
    pub soundwave_seed_tracks: Vec<WaveSeedItem>,
    pub soundwave_seed_artists: Vec<WaveSeedItem>,
    pub soundwave_vibe: String,
    pub soundwave_energy: f32,
    pub soundwave_mood: f32,
    pub soundwave_focus: f32,
    pub soundwave_source_balance: f32,
    pub soundwave_era: String,
    pub soundwave_duration: String,
    pub soundwave_vocals: String,
    pub soundwave_exclude_genres: Vec<String>,
    pub soundwave_exclude_languages: Vec<String>,
    pub soundwave_avoid_tracks: Vec<WaveSeedItem>,
    pub soundwave_avoid_artists: Vec<WaveSeedItem>,
    pub soundwave_cluster: Option<u8>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            autoplay: true,
            soundwave_languages: Vec::new(),
            soundwave_genres: Vec::new(),
            soundwave_hide_liked: false,
            soundwave_hide_listened: true,
            soundwave_no_remixes: false,
            soundwave_discovery: 0.5,
            soundwave_popularity: 0.5,
            soundwave_versions: "all".to_owned(),
            soundwave_anchor: "library".to_owned(),
            soundwave_seed_tracks: Vec::new(),
            soundwave_seed_artists: Vec::new(),
            soundwave_vibe: String::new(),
            soundwave_energy: 0.5,
            soundwave_mood: 0.5,
            soundwave_focus: 0.5,
            soundwave_source_balance: 0.5,
            soundwave_era: "all".to_owned(),
            soundwave_duration: "all".to_owned(),
            soundwave_vocals: "all".to_owned(),
            soundwave_exclude_genres: Vec::new(),
            soundwave_exclude_languages: Vec::new(),
            soundwave_avoid_tracks: Vec::new(),
            soundwave_avoid_artists: Vec::new(),
            soundwave_cluster: None,
        }
    }
}

pub(crate) fn prefs(store: &Store) -> Prefs {
    store
        .get(sc_settings::SLICE_KEY)
        .and_then(|slice| Prefs::deserialize(&*slice.value).ok())
        .unwrap_or_default()
}
