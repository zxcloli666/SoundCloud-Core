use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapTrackRef, default_true};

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
