use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{
    RecapArtist, RecapBadge, RecapCalendarDay, RecapEra, RecapInsights, RecapQuiz, RecapRhythm,
    RecapSonicDna, RecapSoundTwin, RecapTrack, default_true,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RecapStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Insufficient,
    Closed,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RecapActKind {
    Opening,
    TimeAndScale,
    QuizArtist,
    TopArtist,
    TopArtists,
    QuizTrack,
    TopTrack,
    TopTracks,
    SignatureMoment,
    NightVsDay,
    SoundTwin,
    TasteCoords,
    ArchetypeFinale,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapWindowStatus {
    pub open: bool,
    pub active_year: Option<i32>,
    pub server_time: String,
    pub opens_at: String,
    pub closes_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapState {
    pub status: RecapStatus,
    pub window: Option<RecapWindowStatus>,
    pub window_year: Option<i32>,
    pub selected_year: Option<i32>,
    pub available_years: Vec<i32>,
    pub acts: Vec<RecapActKind>,
    pub data: Option<RecapData>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapData {
    pub year: i32,
    pub available_years: Vec<i32>,
    pub generated_at: String,
    pub window: RecapWindowStatus,
    pub min_plays_required: u32,
    pub ready: bool,
    #[serde(default = "default_true")]
    pub twin_visible: bool,
    pub totals: RecapTotals,
    pub archetype: RecapArchetype,
    pub top_tracks: Vec<RecapTrack>,
    pub top_artists: Vec<RecapArtist>,
    pub insights: RecapInsights,
    pub rhythm: RecapRhythm,
    pub eras: Vec<RecapEra>,
    pub calendar: Vec<RecapCalendarDay>,
    pub sonic: RecapSonicDna,
    pub sound_twin: Option<RecapSoundTwin>,
    pub quiz: Option<RecapQuiz>,
    pub badges: Vec<RecapBadge>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapTotals {
    pub plays: u32,
    pub listened_ms: u64,
    pub minutes: u32,
    pub hours: u32,
    pub days: u32,
    pub unique_tracks: u32,
    pub unique_artists: u32,
    pub active_days: u32,
    pub avg_completion_pct: u32,
    pub likes_added: u32,
    pub superlikes_added: u32,
    pub dislikes_added: u32,
    pub blocked_artists_count: u32,
    #[serde(default)]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    pub total_desktop_listeners: Option<u32>,
    pub prev_year: Option<RecapPrevYear>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapPrevYear {
    pub year: i32,
    pub plays: u32,
    pub minutes: u32,
    pub plays_delta_pct: Option<i32>,
    pub minutes_delta_pct: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapArchetype {
    pub id: String,
    pub dna_code: String,
    pub accent_hue: u16,
    pub traits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapHighlight {
    pub start_ms: u32,
    pub length_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapLyricLine {
    pub text: String,
    pub time_ms: u32,
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapTrackRef {
    pub urn: String,
    pub sc_track_id: String,
    pub title: String,
    pub artist_name: String,
    pub artist_urn: Option<String>,
    pub artwork_url: Option<String>,
    pub duration_ms: u32,
    pub highlight: Option<RecapHighlight>,
    #[serde(default)]
    pub plays: Option<u32>,
}
