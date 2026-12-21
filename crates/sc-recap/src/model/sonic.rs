use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapHighlight, RecapTrackRef};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicDna {
    #[serde(alias = "diversityScore")]
    pub diversity_score: u32,
    #[serde(alias = "mertCoverageCount")]
    pub mert_coverage_count: u32,
    pub axes: Vec<RecapSonicAxis>,
    pub galaxy: Vec<RecapGalaxyPoint>,
    pub clusters: Vec<RecapSonicCluster>,
    pub opposites: Option<RecapSonicOpposites>,
    #[serde(alias = "pivotMonth")]
    pub pivot_month: Option<RecapSonicPivot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapSonicAxis {
    pub id: String,
    pub value: u32,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapGalaxyPoint {
    pub urn: String,
    #[serde(alias = "scTrackId")]
    pub sc_track_id: String,
    pub title: String,
    #[serde(alias = "artistName")]
    pub artist_name: String,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    pub x: f32,
    pub y: f32,
    #[serde(alias = "clusterId")]
    pub cluster_id: u8,
    pub plays: u32,
    pub highlight: Option<RecapHighlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicCluster {
    pub id: u8,
    #[serde(alias = "labelKey")]
    pub label_key: String,
    #[serde(alias = "sharePct")]
    pub share_pct: u32,
    #[serde(alias = "topGenre")]
    pub top_genre: Option<String>,
    #[serde(alias = "colorHex")]
    pub color_hex: String,
    #[serde(alias = "representativeTrack")]
    pub representative_track: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RecapSonicOpposites {
    #[serde(alias = "similarityPct")]
    pub similarity_pct: u32,
    #[serde(alias = "distancePct")]
    pub distance_pct: u32,
    #[serde(alias = "trackA")]
    pub track_a: RecapTrackRef,
    #[serde(alias = "trackB")]
    pub track_b: RecapTrackRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct RecapSonicPivot {
    pub month: u8,
    #[serde(alias = "fromMonth")]
    pub from_month: u8,
    #[serde(alias = "shiftPct")]
    pub shift_pct: u32,
    #[serde(alias = "beforeTrack")]
    pub before_track: Option<RecapTrackRef>,
    #[serde(alias = "afterTrack")]
    pub after_track: Option<RecapTrackRef>,
}
