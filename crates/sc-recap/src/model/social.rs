use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapTrackRef, default_true};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapSoundTwin {
    pub kind: String,
    #[serde(alias = "similarityPct")]
    pub similarity_pct: u32,
    #[serde(default)]
    #[serde(alias = "isRevealed")]
    pub is_revealed: bool,
    #[serde(default = "default_true")]
    #[serde(alias = "selfVisible")]
    pub self_visible: bool,
    pub name: String,
    pub urn: Option<String>,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    #[serde(alias = "subtitleKey")]
    pub subtitle_key: String,
    #[serde(default)]
    #[serde(alias = "clueCity")]
    pub clue_city: Option<String>,
    #[serde(default)]
    #[serde(alias = "clueCountry")]
    pub clue_country: Option<String>,
    #[serde(default)]
    #[serde(alias = "sharedGenre")]
    pub shared_genre: Option<String>,
    #[serde(default)]
    #[serde(alias = "sharedArtistName")]
    pub shared_artist_name: Option<String>,
    #[serde(default)]
    #[serde(alias = "sharedTracksCount")]
    pub shared_tracks_count: u32,
    #[serde(default)]
    #[serde(alias = "clusterSize")]
    pub cluster_size: u32,
    #[serde(default)]
    #[serde(alias = "twinHours")]
    pub twin_hours: Option<u32>,
    #[serde(default)]
    #[serde(alias = "twinPlays")]
    pub twin_plays: Option<u32>,
    #[serde(default)]
    #[serde(alias = "twinPeakHour")]
    pub twin_peak_hour: Option<u8>,
    #[serde(default)]
    #[serde(alias = "twinRhythmKey")]
    pub twin_rhythm_key: Option<String>,
    #[serde(default)]
    #[serde(alias = "twinDesktopSinceYear")]
    pub twin_desktop_since_year: Option<i32>,
    #[serde(default)]
    #[serde(alias = "twinPlatform")]
    pub twin_platform: Option<String>,
    #[serde(default)]
    #[serde(alias = "twinAuraHex")]
    pub twin_aura_hex: Option<String>,
    #[serde(alias = "sharedTracks")]
    pub shared_tracks: Vec<RecapTrackRef>,
    #[serde(alias = "giftTracks")]
    pub gift_tracks: Vec<RecapTrackRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapQuiz {
    #[serde(alias = "topTrackChoices")]
    pub top_track_choices: Vec<RecapQuizTrackOption>,
    #[serde(alias = "correctTrackUrn")]
    pub correct_track_urn: String,
    #[serde(alias = "topArtistChoices")]
    pub top_artist_choices: Vec<RecapQuizArtistOption>,
    #[serde(alias = "correctArtistKey")]
    pub correct_artist_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapQuizTrackOption {
    pub urn: String,
    pub title: String,
    #[serde(alias = "artistName")]
    pub artist_name: String,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapQuizArtistOption {
    #[serde(alias = "artistKey")]
    pub artist_key: String,
    pub name: String,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(optional_fields = nullable)]
pub struct RecapLoadArgs {
    pub year: Option<i32>,
    pub force: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapTwinVisibilityArgs {
    pub visible: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapTwinVisibilityResponse {
    pub visible: bool,
}
