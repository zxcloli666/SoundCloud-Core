use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::fold::fold_name;
use super::title::track_display;
use crate::{Track, TrackAvailability};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ArtistDisplay {
    pub primary: String,
    pub uploader: Option<String>,
    pub is_enriched: bool,
    pub verified: bool,
    pub confidence: Option<f64>,
    pub pending: bool,
    pub upload_kind: Option<String>,
    pub availability: TrackAvailability,
}

pub fn artist_display(track: &Track) -> ArtistDisplay {
    let enrichment = track.enrichment.as_ref();
    let real = enrichment.and_then(|e| e.primary_artist.as_ref());
    let uploader = track.user.username.as_str();
    let availability = enrichment
        .and_then(|e| e.availability)
        .unwrap_or(TrackAvailability::Indexed);
    let pending = enrichment.is_some_and(|e| e.state == "pending")
        || (enrichment.is_none() && availability == TrackAvailability::Indexed);
    let upload_kind = enrichment
        .map(|e| e.upload_kind.as_str())
        .filter(|kind| !kind.is_empty() && *kind != "unknown")
        .map(str::to_string);

    let display = track_display(track);
    let is_enriched = real.is_some_and(|a| !a.name.trim().is_empty());

    if display.artist_line.is_empty() {
        return ArtistDisplay {
            primary: uploader.to_string(),
            uploader: None,
            is_enriched: false,
            verified: false,
            confidence: None,
            pending,
            upload_kind,
            availability,
        };
    }

    let uploader_key = fold_name(uploader);
    let uploader_shown_as_artist = display
        .artist_names
        .iter()
        .any(|name| fold_name(name) == uploader_key);
    let hide_uploader = uploader_shown_as_artist
        || uploader.is_empty()
        || availability != TrackAvailability::Indexed;
    ArtistDisplay {
        primary: display.artist_line,
        uploader: (!hide_uploader).then(|| uploader.to_string()),
        is_enriched,
        verified: real.is_some_and(|a| a.verified),
        confidence: real.map(|a| a.confidence),
        pending: !is_enriched && pending,
        upload_kind,
        availability,
    }
}
