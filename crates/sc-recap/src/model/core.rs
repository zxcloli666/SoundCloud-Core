use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{
    RecapArtist, RecapBadge, RecapCalendarDay, RecapEra, RecapInsights, RecapQuiz, RecapRhythm,
    RecapSonicDna, RecapSoundTwin, RecapTrack, default_true,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
pub enum RecapActKind {
    Opening,
    #[serde(alias = "timeAndScale")]
    TimeAndScale,
    #[serde(alias = "quizArtist")]
    QuizArtist,
    #[serde(alias = "topArtist")]
    TopArtist,
    #[serde(alias = "topArtists")]
    TopArtists,
    #[serde(alias = "quizTrack")]
    QuizTrack,
    #[serde(alias = "topTrack")]
    TopTrack,
    #[serde(alias = "topTracks")]
    TopTracks,
    #[serde(alias = "signatureMoment")]
    SignatureMoment,
    #[serde(alias = "nightVsDay")]
    NightVsDay,
    #[serde(alias = "soundTwin")]
    SoundTwin,
    #[serde(alias = "tasteCoords")]
    TasteCoords,
    #[serde(alias = "archetypeFinale")]
    ArchetypeFinale,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapWindowStatus {
    pub open: bool,
    #[serde(alias = "activeYear")]
    pub active_year: Option<i32>,
    #[serde(alias = "serverTime")]
    pub server_time: String,
    #[serde(alias = "opensAt")]
    pub opens_at: String,
    #[serde(alias = "closesAt")]
    pub closes_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapState {
    pub status: RecapStatus,
    pub window: Option<RecapWindowStatus>,
    #[serde(alias = "windowYear")]
    pub window_year: Option<i32>,
    #[serde(alias = "selectedYear")]
    pub selected_year: Option<i32>,
    #[serde(alias = "availableYears")]
    pub available_years: Vec<i32>,
    pub acts: Vec<RecapActKind>,
    pub data: Option<RecapData>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapData {
    pub year: i32,
    #[serde(alias = "availableYears")]
    pub available_years: Vec<i32>,
    #[serde(alias = "generatedAt")]
    pub generated_at: String,
    pub window: RecapWindowStatus,
    #[serde(alias = "minPlaysRequired")]
    pub min_plays_required: u32,
    pub ready: bool,
    #[serde(default = "default_true")]
    #[serde(alias = "twinVisible")]
    pub twin_visible: bool,
    pub totals: RecapTotals,
    pub archetype: RecapArchetype,
    #[serde(alias = "topTracks")]
    pub top_tracks: Vec<RecapTrack>,
    #[serde(alias = "topArtists")]
    pub top_artists: Vec<RecapArtist>,
    pub insights: RecapInsights,
    pub rhythm: RecapRhythm,
    pub eras: Vec<RecapEra>,
    pub calendar: Vec<RecapCalendarDay>,
    pub sonic: RecapSonicDna,
    #[serde(alias = "soundTwin")]
    pub sound_twin: Option<RecapSoundTwin>,
    pub quiz: Option<RecapQuiz>,
    pub badges: Vec<RecapBadge>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapTotals {
    pub plays: u32,
    #[serde(alias = "listenedMs")]
    pub listened_ms: u64,
    pub minutes: u32,
    pub hours: u32,
    pub days: u32,
    #[serde(alias = "uniqueTracks")]
    pub unique_tracks: u32,
    #[serde(alias = "uniqueArtists")]
    pub unique_artists: u32,
    #[serde(alias = "activeDays")]
    pub active_days: u32,
    #[serde(alias = "avgCompletionPct")]
    pub avg_completion_pct: u32,
    #[serde(alias = "likesAdded")]
    pub likes_added: u32,
    #[serde(alias = "superlikesAdded")]
    pub superlikes_added: u32,
    #[serde(alias = "dislikesAdded")]
    pub dislikes_added: u32,
    #[serde(alias = "blockedArtistsCount")]
    pub blocked_artists_count: u32,
    #[serde(default)]
    #[serde(alias = "topListenerPct")]
    pub top_listener_pct: Option<f32>,
    #[serde(default)]
    #[serde(alias = "totalDesktopListeners")]
    pub total_desktop_listeners: Option<u32>,
    #[serde(alias = "prevYear")]
    pub prev_year: Option<RecapPrevYear>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapPrevYear {
    pub year: i32,
    pub plays: u32,
    pub minutes: u32,
    #[serde(alias = "playsDeltaPct")]
    pub plays_delta_pct: Option<i32>,
    #[serde(alias = "minutesDeltaPct")]
    pub minutes_delta_pct: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapArchetype {
    pub id: String,
    #[serde(alias = "dnaCode")]
    pub dna_code: String,
    #[serde(alias = "accentHue")]
    pub accent_hue: u16,
    pub traits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapHighlight {
    #[serde(alias = "startMs")]
    pub start_ms: u32,
    #[serde(alias = "lengthMs")]
    pub length_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapLyricLine {
    pub text: String,
    #[serde(alias = "timeMs")]
    pub time_ms: u32,
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapTrackRef {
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
    pub highlight: Option<RecapHighlight>,
    #[serde(default)]
    pub plays: Option<u32>,
}
