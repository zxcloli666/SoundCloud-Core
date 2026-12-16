use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{RecapHighlight, RecapTrackRef};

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
