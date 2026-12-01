use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sc_store::legacy::parse_zustand;
use serde::Deserialize;

use crate::covers::{valid_cover_name, valid_id};
use crate::fs::file_name_of;
use crate::stored::{Stored, StoredPlaylist, StoredTrack};

pub const LEGACY_FILE: &str = "sc-local-library.json";

const LEGACY_VERSION: u32 = 1;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct OldState {
    tracks: BTreeMap<String, OldTrack>,
    order: Vec<String>,
    folders: Vec<String>,
    excluded: Vec<String>,
    playlists: Vec<OldPlaylist>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct OldTrack {
    id: String,
    path: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    genre: Option<String>,
    year: Option<u32>,
    track_number: Option<u32>,
    duration_ms: Option<u64>,
    cover: Option<String>,
    bytes: u64,
    modified_at: u64,
    added_at: u64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct OldPlaylist {
    id: String,
    title: String,
    track_ids: Vec<String>,
    created_at: u64,
}

pub(crate) fn import(data_dir: &Path) -> Option<Stored> {
    let path = data_dir.join(LEGACY_FILE);
    let bytes = fs::read(&path).ok()?;
    let doc = match parse_zustand(&bytes) {
        Ok(doc) => doc,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "[Local] old library file is unreadable");
            return None;
        }
    };
    if doc.version != 0 && doc.version != LEGACY_VERSION {
        tracing::info!(
            version = doc.version,
            "[Local] old library file version is not imported"
        );
        return None;
    }
    let old: OldState = match serde_json::from_value(doc.state) {
        Ok(old) => old,
        Err(error) => {
            tracing::warn!(%error, "[Local] old library state does not parse");
            return None;
        }
    };
    let stored = convert(old);
    tracing::info!(
        tracks = stored.tracks.len(),
        playlists = stored.playlists.len(),
        folders = stored.folders.len(),
        "[Local] library imported from the old app file"
    );
    Some(stored)
}

fn convert(old: OldState) -> Stored {
    let mut tracks = BTreeMap::new();
    for (key, item) in old.tracks {
        let id = if !item.id.is_empty() { item.id } else { key };
        if !valid_id(&id) || item.path.trim().is_empty() {
            continue;
        }
        let title = if item.title.trim().is_empty() {
            file_name_of(&item.path)
        } else {
            item.title
        };
        let cover = item.cover.filter(|name| valid_cover_name(name));
        tracks.insert(
            id.clone(),
            StoredTrack {
                id,
                path: item.path,
                title,
                artist: clean_opt(item.artist),
                album: clean_opt(item.album),
                album_artist: clean_opt(item.album_artist),
                genre: clean_opt(item.genre),
                year: item.year.filter(|&y| (1000..=9999).contains(&y)),
                track_number: item.track_number.filter(|&n| n > 0),
                duration_ms: item.duration_ms.filter(|&d| d > 0),
                cover,
                bytes: item.bytes,
                modified_at: item.modified_at,
                added_at: item.added_at,
            },
        );
    }

    let playlists = old
        .playlists
        .into_iter()
        .map(|playlist| StoredPlaylist {
            id: playlist.id,
            title: playlist.title,
            track_ids: playlist.track_ids,
            created_at: playlist.created_at,
        })
        .collect();

    let mut stored = Stored {
        tracks,
        order: old.order,
        folders: old.folders,
        excluded: old.excluded,
        playlists,
    };
    stored.normalize();
    stored
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
