use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::RecapTrackRef;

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
