use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapHighlight, RecapLyricLine, RecapTrackRef};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapTrack {
    pub urn: String,
    pub sc_track_id: String,
    pub title: String,
    pub artist_name: String,
    pub artist_urn: Option<String>,
    pub artwork_url: Option<String>,
    pub duration_ms: u32,
    pub plays: u32,
    pub listened_ms: u64,
    pub avg_completion_pct: u32,
    pub first_played_at: String,
    pub last_played_at: String,
    pub peak_day: Option<String>,
    pub peak_day_plays: u32,
    pub highlight: Option<RecapHighlight>,
    pub desktop_share_pct: Option<f32>,
    pub desktop_total_plays: Option<u32>,
    #[serde(default)]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    pub track_listeners_count: Option<u32>,
    pub sc_play_count: Option<u64>,
    pub release_year: Option<i32>,
    pub genre: Option<String>,
    pub language: Option<String>,
    pub is_liked: bool,
    pub is_superliked: bool,
    pub skip_count: u32,
    pub has_video: bool,
    pub lyric_line: Option<RecapLyricLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapArtist {
    pub artist_key: String,
    pub canonical_id: Option<String>,
    pub artist_urn: Option<String>,
    pub name: String,
    pub avatar_url: Option<String>,
    pub plays: u32,
    pub listened_ms: u64,
    pub unique_tracks: u32,
    pub share_of_plays_pct: f32,
    pub first_played_at: String,
    pub longest_streak_days: u32,
    pub country: Option<String>,
    pub monthly_listeners: Option<u64>,
    #[serde(default)]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    pub artist_listeners_count: Option<u32>,
    pub top_track_urn: Option<String>,
    pub top_track_title: Option<String>,
    pub top_track_artwork_url: Option<String>,
    pub top_track_highlight: Option<RecapHighlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapRhythm {
    pub listener_kind: String,
    pub kind_share_pct: u32,
    pub peak_weekday: u8,
    pub peak_hour: u8,
    pub by_hour: Vec<u32>,
    pub by_weekday: Vec<u32>,
    pub heatmap_7x24: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapEra {
    pub month: u8,
    pub plays: u32,
    pub minutes: u32,
    pub top_track: Option<RecapTrackRef>,
    pub top_artist_name: Option<String>,
    pub top_genre: Option<String>,
    pub mood_tag: String,
    pub drift_from_prev: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapCalendarDay {
    pub date: String,
    pub plays: u32,
    pub minutes: u32,
    pub top_track_urn: Option<String>,
    pub top_track_title: Option<String>,
    pub top_track_artist: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapBadge {
    pub id: String,
    pub tier: String,
    pub value: String,
}
