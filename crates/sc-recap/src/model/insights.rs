use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::RecapTrackRef;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapInsights {
    #[serde(alias = "dropTrap")]
    pub drop_trap: Option<RecapDropTrap>,
    #[serde(default)]
    #[serde(alias = "repeatStreak")]
    pub repeat_streak: Option<RecapRepeatStreak>,
    #[serde(default)]
    #[serde(alias = "superlikeAnthem")]
    pub superlike_anthem: Option<RecapSecretObsession>,
    #[serde(alias = "desktopCrown")]
    pub desktop_crown: Option<RecapDesktopCrown>,
    #[serde(alias = "secretObsession")]
    pub secret_obsession: Option<RecapSecretObsession>,
    #[serde(alias = "untouchableTrack")]
    pub untouchable_track: Option<RecapUntouchableTrack>,
    #[serde(alias = "loveAtFirstPlay")]
    pub love_at_first_play: Option<RecapLoveAtFirstPlay>,
    #[serde(alias = "skipReflex")]
    pub skip_reflex: Option<RecapSkipReflex>,
    #[serde(alias = "longestMarathon")]
    pub longest_marathon: Option<RecapMarathon>,
    #[serde(alias = "bingeDay")]
    pub binge_day: Option<RecapBingeDay>,
    #[serde(alias = "recordDay")]
    pub record_day: Option<RecapRecordDay>,
    #[serde(alias = "longestStreak")]
    pub longest_streak: Option<RecapStreak>,
    #[serde(alias = "firstTrackOfYear")]
    pub first_track_of_year: Option<RecapMilestoneTrack>,
    #[serde(alias = "lastTrackOfYear")]
    pub last_track_of_year: Option<RecapMilestoneTrack>,
    pub underground: Option<RecapUnderground>,
    #[serde(alias = "timeMachine")]
    pub time_machine: Option<RecapTimeMachine>,
    pub geography: Option<RecapGeography>,
    #[serde(alias = "contrast3amVsDay")]
    pub contrast_3am_vs_day: Option<RecapDayNightContrast>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapDropTrap {
    pub track: RecapTrackRef,
    #[serde(alias = "momentMs")]
    pub moment_ms: u32,
    #[serde(alias = "rewindsCount")]
    pub rewinds_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapRepeatStreak {
    pub track: RecapTrackRef,
    pub count: u32,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapDesktopCrown {
    pub track: RecapTrackRef,
    #[serde(alias = "userPlays")]
    pub user_plays: u32,
    #[serde(alias = "totalDesktopPlays")]
    pub total_desktop_plays: u32,
    #[serde(alias = "sharePct")]
    pub share_pct: f32,
    #[serde(alias = "isSoleListener")]
    pub is_sole_listener: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapSecretObsession {
    pub track: RecapTrackRef,
    pub plays: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapUntouchableTrack {
    pub track: RecapTrackRef,
    pub plays: u32,
    #[serde(alias = "avgCompletionPct")]
    pub avg_completion_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapLoveAtFirstPlay {
    pub track: RecapTrackRef,
    #[serde(alias = "secondsToLike")]
    pub seconds_to_like: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapSkipReflex {
    #[serde(alias = "totalSkips")]
    pub total_skips: u32,
    #[serde(alias = "medianSkipSec")]
    pub median_skip_sec: u32,
    #[serde(alias = "skipRatePct")]
    pub skip_rate_pct: u32,
    #[serde(alias = "mostSkippedTrack")]
    pub most_skipped_track: Option<RecapTrackRef>,
    #[serde(alias = "mostSkippedCount")]
    pub most_skipped_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapMarathon {
    pub date: String,
    #[serde(alias = "startHour")]
    pub start_hour: u8,
    #[serde(alias = "startMin")]
    pub start_min: u8,
    #[serde(alias = "endHour")]
    pub end_hour: u8,
    #[serde(alias = "endMin")]
    pub end_min: u8,
    #[serde(alias = "durationMinutes")]
    pub duration_minutes: u32,
    #[serde(alias = "tracksCount")]
    pub tracks_count: u32,
    #[serde(alias = "topTrack")]
    pub top_track: Option<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapBingeDay {
    pub date: String,
    #[serde(alias = "playsInDay")]
    pub plays_in_day: u32,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapRecordDay {
    pub date: String,
    pub plays: u32,
    pub minutes: u32,
    #[serde(alias = "topTrack")]
    pub top_track: Option<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapStreak {
    pub days: u32,
    #[serde(alias = "startDate")]
    pub start_date: String,
    #[serde(alias = "endDate")]
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapMilestoneTrack {
    #[serde(alias = "playedAt")]
    pub played_at: String,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapUnderground {
    #[serde(alias = "undergroundScorePct")]
    pub underground_score_pct: u32,
    #[serde(alias = "rarestGem")]
    pub rarest_gem: Option<RecapRareGem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapRareGem {
    pub track: RecapTrackRef,
    pub plays: u32,
    #[serde(alias = "scPlayCount")]
    pub sc_play_count: u64,
    #[serde(alias = "artistMonthlyListeners")]
    pub artist_monthly_listeners: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapTimeMachine {
    #[serde(alias = "medianReleaseYear")]
    pub median_release_year: i32,
    #[serde(alias = "musicAgeYears")]
    pub music_age_years: u32,
    #[serde(alias = "oldestTrack")]
    pub oldest_track: Option<RecapDatedTrack>,
    #[serde(alias = "newestTrack")]
    pub newest_track: Option<RecapDatedTrack>,
    pub decades: Vec<RecapDecadeBucket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapDatedTrack {
    #[serde(alias = "releaseYear")]
    pub release_year: i32,
    pub track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapDecadeBucket {
    pub decade: i32,
    pub plays: u32,
    #[serde(alias = "sharePct")]
    pub share_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapGeography {
    #[serde(alias = "countriesCount")]
    pub countries_count: u32,
    #[serde(alias = "languagesCount")]
    pub languages_count: u32,
    #[serde(alias = "topCountries")]
    pub top_countries: Vec<RecapCountryBucket>,
    #[serde(alias = "topLanguages")]
    pub top_languages: Vec<RecapLanguageBucket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapCountryBucket {
    pub code: String,
    pub plays: u32,
    #[serde(alias = "sharePct")]
    pub share_pct: u32,
    #[serde(alias = "topArtistName")]
    pub top_artist_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapLanguageBucket {
    pub code: String,
    pub plays: u32,
    #[serde(alias = "sharePct")]
    pub share_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapDayNightContrast {
    #[serde(alias = "nightSharePct")]
    pub night_share_pct: u32,
    #[serde(alias = "daySharePct")]
    pub day_share_pct: u32,
    #[serde(alias = "nightTrack")]
    pub night_track: Option<RecapTrackRef>,
    #[serde(alias = "dayTrack")]
    pub day_track: Option<RecapTrackRef>,
    #[serde(alias = "nightGenre")]
    pub night_genre: Option<String>,
    #[serde(alias = "dayGenre")]
    pub day_genre: Option<String>,
}
