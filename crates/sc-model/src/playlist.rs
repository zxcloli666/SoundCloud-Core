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

    pub fn has_cover(&self) -> bool {
        self.artwork_url
            .as_deref()
            .is_some_and(|url| !url.is_empty())
    }

    pub fn borrow_track_cover(&mut self) {
        if self.has_cover() {
            return;
        }
        self.artwork_url = self
            .tracks
            .iter()
            .filter_map(|track| track.artwork_url.as_deref())
            .find(|url| !url.is_empty())
            .map(str::to_owned);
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

    fn track(id: i64, artwork: Option<&str>) -> serde_json::Value {
        json!({
            "id": id,
            "urn": format!("soundcloud:tracks:{id}"),
            "title": "t",
            "artwork_url": artwork,
            "user": { "id": 1, "urn": "soundcloud:users:1", "username": "u" }
        })
    }

    #[test]
    fn a_bare_playlist_borrows_the_first_track_cover_it_finds() {
        let mut bare = sample(json!({
            "artwork_url": "",
            "tracks": [track(1, None), track(2, Some("")), track(3, Some("https://a/3.jpg")), track(4, Some("https://a/4.jpg"))]
        }));
        bare.borrow_track_cover();
        assert_eq!(bare.artwork_url.as_deref(), Some("https://a/3.jpg"));

        let mut own = sample(json!({
            "artwork_url": "https://a/own.jpg",
            "tracks": [track(1, Some("https://a/1.jpg"))]
        }));
        own.borrow_track_cover();
        assert_eq!(own.artwork_url.as_deref(), Some("https://a/own.jpg"));

        let mut empty = sample(json!({ "tracks": [track(1, None)] }));
        empty.borrow_track_cover();
        assert_eq!(empty.artwork_url, None);
        assert!(!empty.has_cover());
    }
}
