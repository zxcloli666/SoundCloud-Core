use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapHighlight, RecapLyricLine, RecapTrackRef};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapTrack {
    pub urn: String,
    #[serde(alias = "scTrackId")]
    pub sc_track_id: String,
    pub title: String,
    #[serde(alias = "artistName")]
    pub artist_name: String,
    #[serde(alias = "artistUrn")]
    pub artist_urn: Option<String>,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(alias = "durationMs")]
    pub duration_ms: u32,
    pub plays: u32,
    #[serde(alias = "listenedMs")]
    pub listened_ms: u64,
    #[serde(alias = "avgCompletionPct")]
    pub avg_completion_pct: u32,
    #[serde(alias = "firstPlayedAt")]
    pub first_played_at: String,
    #[serde(alias = "lastPlayedAt")]
    pub last_played_at: String,
    #[serde(alias = "peakDay")]
    pub peak_day: Option<String>,
    #[serde(alias = "peakDayPlays")]
    pub peak_day_plays: u32,
    pub highlight: Option<RecapHighlight>,
    #[serde(alias = "desktopSharePct")]
    pub desktop_share_pct: Option<f32>,
    #[serde(alias = "desktopTotalPlays")]
    pub desktop_total_plays: Option<u32>,
    #[serde(default)]
    #[serde(alias = "topListenerPct")]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    #[serde(alias = "trackListenersCount")]
    pub track_listeners_count: Option<u32>,
    #[serde(alias = "scPlayCount")]
    pub sc_play_count: Option<u64>,
    #[serde(alias = "releaseYear")]
    pub release_year: Option<i32>,
    pub genre: Option<String>,
    pub language: Option<String>,
    #[serde(alias = "isLiked")]
    pub is_liked: bool,
    #[serde(alias = "isSuperliked")]
    pub is_superliked: bool,
    #[serde(alias = "skipCount")]
    pub skip_count: u32,
    #[serde(alias = "hasVideo")]
    pub has_video: bool,
    #[serde(alias = "lyricLine")]
    pub lyric_line: Option<RecapLyricLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapArtist {
    #[serde(alias = "artistKey")]
    pub artist_key: String,
    #[serde(alias = "canonicalId")]
    pub canonical_id: Option<String>,
    #[serde(alias = "artistUrn")]
    pub artist_urn: Option<String>,
    pub name: String,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    pub plays: u32,
    #[serde(alias = "listenedMs")]
    pub listened_ms: u64,
    #[serde(alias = "uniqueTracks")]
    pub unique_tracks: u32,
    #[serde(alias = "shareOfPlaysPct")]
    pub share_of_plays_pct: f32,
    #[serde(alias = "firstPlayedAt")]
    pub first_played_at: String,
    #[serde(alias = "longestStreakDays")]
    pub longest_streak_days: u32,
    pub country: Option<String>,
    #[serde(alias = "monthlyListeners")]
    pub monthly_listeners: Option<u64>,
    #[serde(default)]
    #[serde(alias = "topListenerPct")]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    #[serde(alias = "artistListenersCount")]
    pub artist_listeners_count: Option<u32>,
    #[serde(alias = "topTrackUrn")]
    pub top_track_urn: Option<String>,
    #[serde(alias = "topTrackTitle")]
    pub top_track_title: Option<String>,
    #[serde(alias = "topTrackArtworkUrl")]
    pub top_track_artwork_url: Option<String>,
    #[serde(alias = "topTrackHighlight")]
    pub top_track_highlight: Option<RecapHighlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapRhythm {
    #[serde(alias = "listenerKind")]
    pub listener_kind: String,
    #[serde(alias = "kindSharePct")]
    pub kind_share_pct: u32,
    #[serde(alias = "peakWeekday")]
    pub peak_weekday: u8,
    #[serde(alias = "peakHour")]
    pub peak_hour: u8,
    #[serde(alias = "byHour")]
    pub by_hour: Vec<u32>,
    #[serde(alias = "byWeekday")]
    pub by_weekday: Vec<u32>,
    #[serde(alias = "heatmap7x24")]
    pub heatmap_7x24: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapEra {
    pub month: u8,
    pub plays: u32,
    pub minutes: u32,
    #[serde(alias = "topTrack")]
    pub top_track: Option<RecapTrackRef>,
    #[serde(alias = "topArtistName")]
    pub top_artist_name: Option<String>,
    #[serde(alias = "topGenre")]
    pub top_genre: Option<String>,
    #[serde(alias = "moodTag")]
    pub mood_tag: String,
    #[serde(alias = "driftFromPrev")]
    pub drift_from_prev: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapCalendarDay {
    pub date: String,
    pub plays: u32,
    pub minutes: u32,
    #[serde(alias = "topTrackUrn")]
    pub top_track_urn: Option<String>,
    #[serde(alias = "topTrackTitle")]
    pub top_track_title: Option<String>,
    #[serde(alias = "topTrackArtist")]
    pub top_track_artist: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapBadge {
    pub id: String,
    pub tier: String,
    pub value: String,
}
