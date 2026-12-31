use std::collections::{BTreeMap, HashSet};

use crate::eq::{
    EQ_CUSTOM_PRESET_LIMIT, EQ_MAX_GAIN, EQ_MIN_GAIN, EQ_PREAMP_MAX, EQ_PREAMP_MIN,
    clean_preset_name, is_valid_preset_id,
};
use crate::limits::{normalize_audio_cache_limit, normalize_image_cache_limit};
use crate::types::{CROSSFADE_MAX_SEC, EqCustomPreset, Settings, TrackSort, TrackTrim, VideoKind};
use crate::wave::{
    clamp_unit, clean_active_preset, clean_presets, clean_seeds, normalize_anchor,
    normalize_versions,
};

const MAX_KEYWORD_LENGTH: usize = 60;

pub(crate) fn normalize(settings: &mut Settings) {
    settings.audio_cache_limit_mb =
        normalize_audio_cache_limit(settings.audio_cache_limit_mb as f64);
    settings.image_cache_limit_mb =
        normalize_image_cache_limit(settings.image_cache_limit_mb as f64);
    settings.video_cache_limit_mb =
        normalize_image_cache_limit(settings.video_cache_limit_mb as f64);
    clamp_gains(&mut settings.eq_gains);
    settings.eq_preamp = settings.eq_preamp.and_then(clamp_preamp);
    settings.eq_custom_presets =
        clean_custom_presets(std::mem::take(&mut settings.eq_custom_presets));
    if !is_valid_preset_id(&settings.eq_preset, &settings.eq_custom_presets) {
        settings.eq_preset = "custom".to_owned();
    }
    settings.crossfade_sec = settings.crossfade_sec.min(CROSSFADE_MAX_SEC);
    settings.soundwave_languages = clean_tags(&settings.soundwave_languages);
    settings.soundwave_genres = clean_tags(&settings.soundwave_genres);
    settings.soundwave_discovery = clamp_unit(settings.soundwave_discovery);
    settings.soundwave_popularity = clamp_unit(settings.soundwave_popularity);
    settings.soundwave_versions = normalize_versions(&settings.soundwave_versions);
    if settings.soundwave_versions != "all" {
        settings.soundwave_no_remixes = true;
    } else if settings.soundwave_no_remixes {
        settings.soundwave_versions = "no_remixes".to_owned();
    }
    settings.soundwave_anchor = normalize_anchor(&settings.soundwave_anchor);
    let (seed_tracks, seed_artists) = clean_seeds(
        std::mem::take(&mut settings.soundwave_seed_tracks),
        std::mem::take(&mut settings.soundwave_seed_artists),
    );
    settings.soundwave_seed_tracks = seed_tracks;
    settings.soundwave_seed_artists = seed_artists;
    settings.soundwave_active_preset = clean_active_preset(settings.soundwave_active_preset.take());
    settings.soundwave_presets = clean_presets(std::mem::take(&mut settings.soundwave_presets));
    settings.blocked_keywords = clean_keywords(&settings.blocked_keywords);
    settings.video_order = normalize_video_order(&settings.video_order);
    settings.video_cover_opacity = if settings.video_cover_opacity.is_finite() {
        settings.video_cover_opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    settings.video_off = dedup_video_kinds(&settings.video_off);
    settings.playlist_sorts = clean_playlist_sorts(std::mem::take(&mut settings.playlist_sorts));
    settings.track_trims = clean_track_trims(std::mem::take(&mut settings.track_trims));
    settings.liked_catalog_albums = clean_tags(&settings.liked_catalog_albums);
}

fn clamp_gains(gains: &mut [f64; 10]) {
    for gain in gains {
        *gain = if gain.is_finite() {
            gain.clamp(EQ_MIN_GAIN, EQ_MAX_GAIN)
        } else {
            0.0
        };
    }
}

fn clamp_preamp(preamp: f64) -> Option<f64> {
    preamp
        .is_finite()
        .then(|| preamp.clamp(EQ_PREAMP_MIN, EQ_PREAMP_MAX))
}

fn clean_custom_presets(presets: Vec<EqCustomPreset>) -> Vec<EqCustomPreset> {
    let mut seen_ids = HashSet::with_capacity(presets.len());
    let mut out = Vec::with_capacity(presets.len().min(EQ_CUSTOM_PRESET_LIMIT));
    for mut item in presets {
        if out.len() >= EQ_CUSTOM_PRESET_LIMIT {
            break;
        }
        let id = item.id.trim().to_owned();
        if id.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }
        let name = clean_preset_name(&item.name);
        if name.is_empty() {
            continue;
        }
        clamp_gains(&mut item.gains);
        out.push(EqCustomPreset {
            id,
            name,
            gains: item.gains,
            preamp: item.preamp.and_then(clamp_preamp),
        });
    }
    out
}

fn normalize_video_order(order: &[VideoKind]) -> Vec<VideoKind> {
    let mut out = Vec::with_capacity(VideoKind::ALL.len());
    for &kind in order {
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    for kind in VideoKind::ALL {
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    out
}

fn dedup_video_kinds(kinds: &[VideoKind]) -> Vec<VideoKind> {
    let mut out = Vec::with_capacity(kinds.len());
    for &kind in kinds {
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    out
}

pub(crate) fn clean_tags(items: &[String]) -> Vec<String> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let trimmed = item.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn clean_keywords(items: &[String]) -> Vec<String> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let collapsed: String = item.split_whitespace().collect::<Vec<_>>().join(" ");
        let truncated: String = collapsed.chars().take(MAX_KEYWORD_LENGTH).collect();
        let trimmed = truncated.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_lowercase()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn clean_playlist_sorts(sorts: BTreeMap<String, TrackSort>) -> BTreeMap<String, TrackSort> {
    let mut out = BTreeMap::new();
    for (urn, sort) in sorts {
        let trimmed = urn.trim();
        if !trimmed.is_empty() && sort != TrackSort::Default {
            out.insert(trimmed.to_owned(), sort);
        }
    }
    out
}

fn clean_track_trims(trims: BTreeMap<String, TrackTrim>) -> BTreeMap<String, TrackTrim> {
    let mut out = BTreeMap::new();
    for (urn, trim) in trims {
        let trimmed = urn.trim();
        if !trimmed.is_empty()
            && let Some(clean) = trim.normalized()
        {
            out.insert(trimmed.to_owned(), clean);
        }
    }
    out
}
