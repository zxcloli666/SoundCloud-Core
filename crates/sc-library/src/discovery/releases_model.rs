use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct ReleaseAlbum {
    pub key: String,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub sc_playlist_urn: Option<String>,
    pub title: String,
    pub artist_name: String,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub release_type: String,
    #[serde(default)]
    pub track_count: u32,
    #[serde(default)]
    pub available_track_count: u32,
    #[serde(default)]
    pub released_at: Option<String>,
    #[serde(default)]
    pub track_urns: Vec<String>,
}

impl ReleaseAlbum {
    pub fn is_heard(&self, heard: &HashSet<&str>) -> bool {
        self.track_urns
            .iter()
            .any(|urn| heard.contains(urn.as_str()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub enum ReleaseEntry {
    Album {
        album: ReleaseAlbum,
    },
    Track {
        urn: String,
        #[serde(default)]
        released_at: Option<String>,
    },
}

impl ReleaseEntry {
    pub fn key(&self) -> &str {
        match self {
            Self::Album { album } => &album.key,
            Self::Track { urn, .. } => urn,
        }
    }

    pub fn is_heard(&self, heard: &HashSet<&str>) -> bool {
        match self {
            Self::Album { album } => album.is_heard(heard),
            Self::Track { urn, .. } => heard.contains(urn.as_str()),
        }
    }
}

pub fn is_unreleased_snippet_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.ends_with('*') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("(snippet)") || lower.contains("[snippet]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_is_unheard_when_zero_tracks_played_and_heard_when_any_played() {
        let album = ReleaseAlbum {
            key: "album:1".into(),
            album_id: Some("1".into()),
            sc_playlist_urn: Some("soundcloud:playlists:1".into()),
            title: "SAME AS ME".into(),
            artist_name: "dekma".into(),
            artist_id: Some("a1".into()),
            cover_url: None,
            release_type: "album".into(),
            track_count: 24,
            available_track_count: 24,
            released_at: Some("2026-12-25T00:43:00Z".into()),
            track_urns: vec!["soundcloud:tracks:1".into(), "soundcloud:tracks:2".into()],
        };
        let empty: HashSet<&str> = HashSet::new();
        assert!(!album.is_heard(&empty));
        let partial: HashSet<&str> = ["soundcloud:tracks:2"].into_iter().collect();
        assert!(album.is_heard(&partial));
    }

    #[test]
    fn detects_genius_unreleased_snippet_titles() {
        assert!(is_unreleased_snippet_title("Track Name*"));
        assert!(is_unreleased_snippet_title("Track Name (Snippet)"));
        assert!(is_unreleased_snippet_title("Track Name [snippet]"));
        assert!(!is_unreleased_snippet_title("SAME AS ME"));
    }
}
