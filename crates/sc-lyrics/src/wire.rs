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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AlignStatus {
    Available,
    Queued,
    Synced,
    Unavailable,
}

#[derive(Debug, Deserialize)]
pub struct AlignWire {
    pub status: AlignStatus,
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
    #[serde(default)]
    pub align_status: Option<AlignStatus>,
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
    #[serde(default)]
    pub synced_words: Option<String>,
    pub plain_text: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_deserializes_with_and_without_align_status() {
        let without: Wire = serde_json::from_str(
            r#"{"syncedLrc":null,"plainText":"hello","source":"genius","status":"found"}"#,
        )
        .unwrap();
        assert_eq!(without.align_status, None);

        let with: Wire = serde_json::from_str(
            r#"{"syncedLrc":null,"plainText":"hello","source":"genius","status":"found","alignStatus":"available"}"#,
        )
        .unwrap();
        assert_eq!(with.align_status, Some(AlignStatus::Available));

        let queued: Wire = serde_json::from_str(
            r#"{"syncedLrc":null,"plainText":"hello","source":"genius","status":"found","alignStatus":"queued"}"#,
        )
        .unwrap();
        assert_eq!(queued.align_status, Some(AlignStatus::Queued));
    }

    #[test]
    fn align_wire_deserializes_all_statuses() {
        for (raw, want) in [
            ("available", AlignStatus::Available),
            ("queued", AlignStatus::Queued),
            ("synced", AlignStatus::Synced),
            ("unavailable", AlignStatus::Unavailable),
        ] {
            let parsed: AlignWire =
                serde_json::from_str(&format!(r#"{{"status":"{raw}"}}"#)).unwrap();
            assert_eq!(parsed.status, want);
        }
    }
}
