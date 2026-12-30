use sc_app::Store;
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
        }
    }
}

pub(crate) fn prefs(store: &Store) -> Prefs {
    store
        .get(sc_settings::SLICE_KEY)
        .and_then(|slice| Prefs::deserialize(&*slice.value).ok())
        .unwrap_or_default()
}
