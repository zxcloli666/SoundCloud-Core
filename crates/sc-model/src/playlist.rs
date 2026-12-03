use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Track, User};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlaylistKind {
    Playlist,
    Album,
    Ep,
    Single,
    Compilation,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct Playlist {
    pub kind: Option<PlaylistKind>,
    #[ts(type = "number")]
    pub id: i64,
    pub urn: String,
    pub title: String,
    pub permalink_url: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub duration: u32,
    pub artwork_url: Option<String>,
    pub genre: Option<String>,
    pub tag_list: Option<String>,
    #[serde(default)]
    pub track_count: u32,
    pub likes_count: Option<u32>,
    pub repost_count: Option<u32>,
    pub release_year: Option<u32>,
    pub release_date: Option<String>,
    pub label_name: Option<String>,
    pub created_at: Option<String>,
    pub last_modified: Option<String>,
    pub sharing: Option<String>,
    #[serde(default)]
    pub set_type: Option<String>,
    pub playlist_type: Option<String>,
    pub user_favorite: Option<bool>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    pub user: User,
}

impl Playlist {
    pub fn release_kind(&self) -> Option<PlaylistKind> {
        if let Some(kind) = self.kind
            && is_release_kind(kind)
        {
            return Some(kind);
        }
        let raw = self
            .set_type
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.playlist_type.as_deref())?;
        parse_release_kind(raw)
    }

    pub fn is_release(&self) -> bool {
        self.release_kind().is_some()
    }
}

fn is_release_kind(kind: PlaylistKind) -> bool {
    matches!(
        kind,
        PlaylistKind::Album | PlaylistKind::Ep | PlaylistKind::Single | PlaylistKind::Compilation
    )
}

fn parse_release_kind(raw: &str) -> Option<PlaylistKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "album" => Some(PlaylistKind::Album),
        "ep" => Some(PlaylistKind::Ep),
        "single" => Some(PlaylistKind::Single),
        "compilation" => Some(PlaylistKind::Compilation),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(extra: serde_json::Value) -> Playlist {
        let mut base = json!({
            "id": 1,
            "urn": "soundcloud:playlists:1",
            "title": "Test",
            "user": { "id": 1, "urn": "soundcloud:users:1", "username": "u" }
        });
        if let (Some(dst), Some(src)) = (base.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value(base).expect("playlist")
    }

    #[test]
    fn release_kind_checks_kind_set_type_and_playlist_type() {
        assert_eq!(sample(json!({})).release_kind(), None);
        assert_eq!(sample(json!({ "kind": "playlist" })).release_kind(), None);
        assert_eq!(
            sample(json!({ "kind": "album" })).release_kind(),
            Some(PlaylistKind::Album)
        );
        assert_eq!(
            sample(json!({ "set_type": "EP" })).release_kind(),
            Some(PlaylistKind::Ep)
        );
        assert_eq!(
            sample(json!({ "playlist_type": "single" })).release_kind(),
            Some(PlaylistKind::Single)
        );
        assert!(sample(json!({ "playlist_type": "compilation" })).is_release());
        assert!(!sample(json!({ "playlist_type": "playlist" })).is_release());
    }
}
