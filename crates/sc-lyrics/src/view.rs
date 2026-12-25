use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::wire::{AlignStatus, Source};

pub const FAMILY: &str = "lyrics:";
pub const ACTIVE_KEY: &str = "lyrics.active";
pub const COMMENTS_KEY: &str = "lyrics.comments";
pub const FIND_KEY: &str = "lyrics.find";
pub const NOTICE_EVENT: &str = "lyrics.notice";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum LyricsStatus {
    Loading,
    None,
    Plain,
    Synced,
    Pending,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum EditTab {
    Find,
    Paste,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct Mark {
    pub t: f64,
    pub p: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
    pub pause: bool,
    pub duration: Option<f64>,
    pub words: bool,
    pub marks: Vec<Mark>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LyricsEntry {
    pub status: LyricsStatus,
    pub rev: u32,
    pub polling: bool,
    pub source: Source,
    pub language: Option<String>,
    pub own: bool,
    #[ts(type = "number | null")]
    pub lrclib_id: Option<i64>,
    pub unsynced: bool,
    pub plain: Option<String>,
    pub lines: Vec<LyricLine>,
    pub has_words: bool,
    pub offset: f64,
    pub edit: EditTab,
    pub align_status: Option<AlignStatus>,
    pub align_requesting: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct LyricsActive {
    pub track: Option<String>,
    pub rev: u32,
    pub line: Option<usize>,
    pub speech: Option<usize>,
    pub word: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct Span {
    pub from: usize,
    pub to: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct CommentsTimeline {
    pub track: Option<String>,
    pub loading: bool,
    pub items: Vec<String>,
    pub active: Option<usize>,
    pub shown: Option<Span>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct FindPick {
    #[ts(type = "number")]
    pub lrclib_id: i64,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub length: String,
    pub same_length: bool,
    pub synced: bool,
    pub preview: Vec<String>,
    pub current: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct FindView {
    pub urn: Option<String>,
    pub query: String,
    pub picks: Vec<FindPick>,
    pub loading: bool,
    pub searching: bool,
    pub failed: bool,
    pub empty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum OwnKind {
    Empty,
    Plain,
    Synced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct OwnCheck {
    pub kind: OwnKind,
    pub lines: usize,
    pub bad_line: Option<usize>,
    pub silent: bool,
    pub too_long: bool,
    pub can_save: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum LyricsNotice {
    SaveRefused {
        urn: String,
    },
    ResetFailed {
        urn: String,
    },
    AlignStarRequired {
        urn: String,
    },
    AlignRateLimited {
        urn: String,
        retry_after: Option<u32>,
    },
    AlignFailed {
        urn: String,
    },
}
