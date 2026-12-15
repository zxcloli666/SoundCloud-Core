use serde::{Deserialize, Serialize};
use ts_rs::TS;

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

fn default_true() -> bool {
    true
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapInsights {
    pub drop_trap: Option<RecapDropTrap>,
    #[serde(default)]
    pub repeat_streak: Option<RecapRepeatStreak>,
    #[serde(default)]
    pub superlike_anthem: Option<RecapSecretObsession>,
    pub desktop_crown: Option<RecapDesktopCrown>,
    pub secret_obsession: Option<RecapSecretObsession>,
    pub untouchable_track: Option<RecapUntouchableTrack>,
    pub love_at_first_play: Option<RecapLoveAtFirstPlay>,
    pub skip_reflex: Option<RecapSkipReflex>,
    pub longest_marathon: Option<RecapMarathon>,
    pub binge_day: Option<RecapBingeDay>,
    pub record_day: Option<RecapRecordDay>,
    pub longest_streak: Option<RecapStreak>,
    pub first_track_of_year: Option<RecapMilestoneTrack>,
    pub last_track_of_year: Option<RecapMilestoneTrack>,
    pub underground: Option<RecapUnderground>,
    pub time_machine: Option<RecapTimeMachine>,
    pub geography: Option<RecapGeography>,
    pub contrast_3am_vs_day: Option<RecapDayNightContrast>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapDropTrap {
    pub track: RecapTrackRef,
    pub moment_ms: u32,
    pub rewinds_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapRepeatStreak {
    pub track: RecapTrackRef,
    pub count: u32,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapDesktopCrown {
    pub track: RecapTrackRef,
    pub user_plays: u32,
    pub total_desktop_plays: u32,
    pub share_pct: f32,
    pub is_sole_listener: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapSecretObsession {
    pub track: RecapTrackRef,
    pub plays: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapUntouchableTrack {
    pub track: RecapTrackRef,
    pub plays: u32,
    pub avg_completion_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapLoveAtFirstPlay {
    pub track: RecapTrackRef,
    pub seconds_to_like: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSkipReflex {
    pub total_skips: u32,
    pub median_skip_sec: u32,
    pub skip_rate_pct: u32,
    pub most_skipped_track: Option<RecapTrackRef>,
    pub most_skipped_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapMarathon {
    pub date: String,
    pub start_hour: u8,
    pub start_min: u8,
    pub end_hour: u8,
    pub end_min: u8,
    pub duration_minutes: u32,
    pub tracks_count: u32,
    pub top_track: Option<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapBingeDay {
    pub date: String,
    pub plays_in_day: u32,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapRecordDay {
    pub date: String,
    pub plays: u32,
    pub minutes: u32,
    pub top_track: Option<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapStreak {
    pub days: u32,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapMilestoneTrack {
    pub played_at: String,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapUnderground {
    pub underground_score_pct: u32,
    pub rarest_gem: Option<RecapRareGem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapRareGem {
    pub track: RecapTrackRef,
    pub plays: u32,
    pub sc_play_count: u64,
    pub artist_monthly_listeners: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapTimeMachine {
    pub median_release_year: i32,
    pub music_age_years: u32,
    pub oldest_track: Option<RecapDatedTrack>,
    pub newest_track: Option<RecapDatedTrack>,
    pub decades: Vec<RecapDecadeBucket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapDatedTrack {
    pub release_year: i32,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapDecadeBucket {
    pub decade: i32,
    pub plays: u32,
    pub share_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapGeography {
    pub countries_count: u32,
    pub languages_count: u32,
    pub top_countries: Vec<RecapCountryBucket>,
    pub top_languages: Vec<RecapLanguageBucket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapCountryBucket {
    pub code: String,
    pub plays: u32,
    pub share_pct: u32,
    pub top_artist_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapLanguageBucket {
    pub code: String,
    pub plays: u32,
    pub share_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapDayNightContrast {
    pub night_share_pct: u32,
    pub day_share_pct: u32,
    pub night_track: Option<RecapTrackRef>,
    pub day_track: Option<RecapTrackRef>,
    pub night_genre: Option<String>,
    pub day_genre: Option<String>,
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicDna {
    pub diversity_score: u32,
    pub mert_coverage_count: u32,
    pub axes: Vec<RecapSonicAxis>,
    pub galaxy: Vec<RecapGalaxyPoint>,
    pub clusters: Vec<RecapSonicCluster>,
    pub opposites: Option<RecapSonicOpposites>,
    pub pivot_month: Option<RecapSonicPivot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapSonicAxis {
    pub id: String,
    pub value: u32,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapGalaxyPoint {
    pub urn: String,
    pub sc_track_id: String,
    pub title: String,
    pub artist_name: String,
    pub artwork_url: Option<String>,
    pub x: f32,
    pub y: f32,
    pub cluster_id: u8,
    pub plays: u32,
    pub highlight: Option<RecapHighlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicCluster {
    pub id: u8,
    pub label_key: String,
    pub share_pct: u32,
    pub top_genre: Option<String>,
    pub color_hex: String,
    pub representative_track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapSonicOpposites {
    pub similarity_pct: u32,
    pub distance_pct: u32,
    pub track_a: RecapTrackRef,
    pub track_b: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicPivot {
    pub month: u8,
    pub from_month: u8,
    pub shift_pct: u32,
    pub before_track: Option<RecapTrackRef>,
    pub after_track: Option<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSoundTwin {
    pub kind: String,
    pub similarity_pct: u32,
    #[serde(default)]
    pub is_revealed: bool,
    #[serde(default = "default_true")]
    pub self_visible: bool,
    pub name: String,
    pub urn: Option<String>,
    pub avatar_url: Option<String>,
    pub subtitle_key: String,
    #[serde(default)]
    pub clue_city: Option<String>,
    #[serde(default)]
    pub clue_country: Option<String>,
    #[serde(default)]
    pub shared_genre: Option<String>,
    #[serde(default)]
    pub shared_artist_name: Option<String>,
    #[serde(default)]
    pub shared_tracks_count: u32,
    #[serde(default)]
    pub cluster_size: u32,
    #[serde(default)]
    pub twin_hours: Option<u32>,
    #[serde(default)]
    pub twin_plays: Option<u32>,
    #[serde(default)]
    pub twin_peak_hour: Option<u8>,
    #[serde(default)]
    pub twin_rhythm_key: Option<String>,
    #[serde(default)]
    pub twin_desktop_since_year: Option<i32>,
    #[serde(default)]
    pub twin_platform: Option<String>,
    #[serde(default)]
    pub twin_aura_hex: Option<String>,
    pub shared_tracks: Vec<RecapTrackRef>,
    pub gift_tracks: Vec<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapQuiz {
    pub top_track_choices: Vec<RecapQuizTrackOption>,
    pub correct_track_urn: String,
    pub top_artist_choices: Vec<RecapQuizArtistOption>,
    pub correct_artist_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapQuizTrackOption {
    pub urn: String,
    pub title: String,
    pub artist_name: String,
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapQuizArtistOption {
    pub artist_key: String,
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapBadge {
    pub id: String,
    pub tier: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(optional_fields = nullable)]
pub struct RecapLoadArgs {
    pub year: Option<i32>,
    pub force: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapTwinVisibilityArgs {
    pub visible: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapTwinVisibilityResponse {
    pub visible: bool,
}
