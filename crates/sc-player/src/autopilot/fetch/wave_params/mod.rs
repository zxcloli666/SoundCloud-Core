mod query;
#[cfg(test)]
mod tests;

use sc_settings::WAVE_CLUSTER_MAX;
use sc_settings::wave::{
    clean_vibe, effective_versions, normalize_anchor, normalize_cluster, normalize_duration,
    normalize_era, normalize_versions, normalize_vocals,
};

use crate::prefs::Prefs;
use crate::recommend::WavePreviewAsk;

pub(super) use query::apply_wave_params;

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
    pub vibe: String,
    pub energy: f32,
    pub mood: f32,
    pub focus: f32,
    pub source_balance: f32,
    pub era: String,
    pub duration: String,
    pub vocals: String,
    pub exclude_genres: Vec<String>,
    pub exclude_languages: Vec<String>,
    pub avoid_tracks: Vec<String>,
    pub avoid_artists: Vec<String>,
    pub cluster: Option<u8>,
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
            vibe: clean_vibe(&prefs.soundwave_vibe),
            energy: prefs.soundwave_energy,
            mood: prefs.soundwave_mood,
            focus: prefs.soundwave_focus,
            source_balance: prefs.soundwave_source_balance,
            era: normalize_era(&prefs.soundwave_era).to_owned(),
            duration: normalize_duration(&prefs.soundwave_duration).to_owned(),
            vocals: normalize_vocals(&prefs.soundwave_vocals).to_owned(),
            exclude_genres: prefs.soundwave_exclude_genres.clone(),
            exclude_languages: prefs.soundwave_exclude_languages.clone(),
            avoid_tracks: prefs
                .soundwave_avoid_tracks
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            avoid_artists: prefs
                .soundwave_avoid_artists
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            cluster: normalize_cluster(prefs.soundwave_cluster),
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
        if let Some(vibe) = &ask.vibe {
            params.vibe = clean_vibe(vibe);
        }
        if let Some(energy) = ask.energy {
            params.energy = energy;
        }
        if let Some(mood) = ask.mood {
            params.mood = mood;
        }
        if let Some(focus) = ask.focus {
            params.focus = focus;
        }
        if let Some(source_balance) = ask.source_balance {
            params.source_balance = source_balance;
        }
        if let Some(era) = &ask.era {
            params.era = normalize_era(era).to_owned();
        }
        if let Some(duration) = &ask.duration {
            params.duration = normalize_duration(duration).to_owned();
        }
        if let Some(vocals) = &ask.vocals {
            params.vocals = normalize_vocals(vocals).to_owned();
        }
        if let Some(exclude_genres) = &ask.exclude_genres {
            params.exclude_genres = exclude_genres.clone();
        }
        if let Some(exclude_languages) = &ask.exclude_languages {
            params.exclude_languages = exclude_languages.clone();
        }
        if let Some(avoid_tracks) = &ask.avoid_tracks {
            params.avoid_tracks = avoid_tracks.clone();
        }
        if let Some(avoid_artists) = &ask.avoid_artists {
            params.avoid_artists = avoid_artists.clone();
        }
        if ask.clear_cluster == Some(true) {
            params.cluster = None;
        } else if let Some(cluster) = ask.cluster {
            params.cluster = Some(cluster.min(WAVE_CLUSTER_MAX));
        }
        params
    }
}
