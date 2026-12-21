use sc_cache::ExportFormat;
use sc_model::display::track_display;
use sc_model::{Track, TrackAvailability};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExportStatus {
    Preparing,
    Running,
    Done,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CollectionExport {
    pub scope: String,
    pub title: String,
    pub format: ExportFormat,
    pub status: ExportStatus,
    pub cancelling: bool,
    #[ts(type = "number")]
    pub total: usize,
    #[ts(type = "number")]
    pub done: usize,
    #[ts(type = "number")]
    pub failed: usize,
    #[ts(type = "number")]
    pub skipped: usize,
    pub has_file: bool,
}

pub(crate) fn label_of(track: &Track) -> (String, String) {
    let display = track_display(track);
    let title = if display.title.is_empty() {
        track.title.clone()
    } else {
        display.title
    };
    let artist = if display.artist_line.is_empty() {
        track.user.username.clone()
    } else {
        display.artist_line
    };
    (artist, title)
}

pub(crate) fn cover_source(track: &Track) -> Option<String> {
    track
        .artwork_url
        .as_ref()
        .filter(|url| !url.is_empty())
        .map(|url| url.replace("-large", "-t500x500"))
}

pub(crate) fn playable(track: &Track) -> bool {
    track
        .enrichment
        .as_ref()
        .and_then(|enrichment| enrichment.availability)
        .is_none_or(|availability| availability != TrackAvailability::Wanted)
}
