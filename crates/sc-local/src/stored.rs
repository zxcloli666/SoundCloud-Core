use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

use crate::covers::{valid_cover_name, valid_id};
use crate::fs::path_key;
use crate::legacy;

const DOC_NAME: &str = "local";
const DOC_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct StoredTrack {
    pub id: String,
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    #[serde(alias = "albumArtist")]
    pub album_artist: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub year: Option<u32>,
    #[serde(default)]
    #[serde(alias = "trackNumber")]
    pub track_number: Option<u32>,
    #[serde(default)]
    #[serde(alias = "durationMs")]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    #[serde(alias = "modifiedAt")]
    pub modified_at: u64,
    #[serde(default)]
    #[serde(alias = "addedAt")]
    pub added_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct StoredPlaylist {
    pub id: String,
    pub title: String,
    #[serde(default)]
    #[serde(alias = "trackIds")]
    pub track_ids: Vec<String>,
    #[serde(default)]
    #[serde(alias = "createdAt")]
    pub created_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct Stored {
    pub tracks: BTreeMap<String, StoredTrack>,
    pub order: Vec<String>,
    pub folders: Vec<String>,
    pub excluded: Vec<String>,
    pub playlists: Vec<StoredPlaylist>,
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<Stored>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<Stored>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::import(data_dir) {
        doc.set(imported);
    } else {
        let mut normalized = doc.get();
        let before = normalized.clone();
        normalized.normalize();
        if normalized != before {
            doc.set(normalized);
        }
    }
    Ok(doc)
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn unique_paths(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = path_key(trimmed);
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

impl Stored {
    pub(crate) fn normalize(&mut self) {
        self.tracks.retain(|id, track| {
            !id.is_empty() && valid_id(id) && !track.path.trim().is_empty() && track.id == *id
        });
        for track in self.tracks.values_mut() {
            if let Some(cover) = &track.cover
                && !valid_cover_name(cover)
            {
                track.cover = None;
            }
        }

        let mut seen = HashSet::new();
        let mut seen_paths = HashSet::new();
        self.order.retain(|id| {
            let Some(track) = self.tracks.get(id) else {
                return false;
            };
            seen.insert(id.clone()) && seen_paths.insert(path_key(&track.path))
        });
        for (id, track) in &self.tracks {
            if !seen.contains(id) && seen_paths.insert(path_key(&track.path)) {
                seen.insert(id.clone());
                self.order.push(id.clone());
            }
        }
        self.tracks.retain(|id, _| seen.contains(id));

        self.folders = unique_paths(std::mem::take(&mut self.folders));
        self.excluded = unique_paths(std::mem::take(&mut self.excluded));

        let mut seen_playlists = HashSet::new();
        self.playlists.retain_mut(|playlist| {
            let title = playlist.title.trim().to_string();
            if playlist.id.is_empty()
                || title.is_empty()
                || !seen_playlists.insert(playlist.id.clone())
            {
                return false;
            }
            playlist.title = title;
            let mut seen_tracks = HashSet::new();
            playlist
                .track_ids
                .retain(|id| self.tracks.contains_key(id) && seen_tracks.insert(id.clone()));
            true
        });
    }
}
