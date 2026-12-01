use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Lrclib,
    Musixmatch,
    Genius,
    Netease,
    SelfGen,
    User,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WireStatus {
    Found,
    Pending,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Wire {
    pub synced_lrc: Option<String>,
    pub synced_words: Option<String>,
    pub plain_text: Option<String>,
    #[serde(default)]
    pub source: Source,
    pub language: Option<String>,
    #[serde(default)]
    pub status: WireStatus,
    pub own: Option<bool>,
    pub lrclib_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Candidates {
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    pub lrclib_id: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub duration_sec: Option<f64>,
    pub synced_lrc: Option<String>,
    pub plain_text: Option<String>,
}
