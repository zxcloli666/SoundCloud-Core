use std::collections::HashMap;

use sc_i18n::Lang;
use sc_model::{Access, Track, User};

use crate::covers::cover_url;
use crate::fs::{file_extension_upper, file_name_of, under_folder};
use crate::scan::folder_id_for_path;
use crate::stored::{Stored, StoredPlaylist, StoredTrack};
use crate::text::unknown_artist;
use crate::types::{LocalFolder, LocalLibraryView, LocalPlaylistItem, LocalTrackItem};

pub const LOCAL_PREFIX: &str = "local:tracks:";

const RAIL_PREVIEW: usize = 14;
const PLAYLIST_COVERS: usize = 4;

pub fn is_local_urn(urn: &str) -> bool {
    urn.starts_with(LOCAL_PREFIX)
}

pub fn local_urn(id: &str) -> String {
    format!("{LOCAL_PREFIX}{id}")
}

pub fn local_id_of(urn: &str) -> Option<&str> {
    urn.strip_prefix(LOCAL_PREFIX)
}

pub(crate) fn normalize_id(raw: &str) -> &str {
    local_id_of(raw).unwrap_or(raw)
}

pub(crate) fn artist_display(track: &StoredTrack, lang: Lang) -> String {
    track
        .artist
        .as_deref()
        .or(track.album_artist.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| unknown_artist(lang))
}

pub(crate) fn track_to_model(track: &StoredTrack, lang: Lang) -> Track {
    Track {
        id: 0,
        urn: local_urn(&track.id),
        title: track.title.clone(),
        duration: track.duration_ms.unwrap_or(0).min(u32::MAX as u64) as u32,
        full_duration: None,
        artwork_url: track.cover.as_ref().map(|_| cover_url(&track.id)),
        permalink_url: None,
        waveform_url: None,
        genre: track.genre.clone(),
        tag_list: None,
        description: None,
        language: None,
        release_year: track.year,
        release_date: None,
        created_at: None,
        last_modified: None,
        sharing: None,
        comment_count: None,
        playback_count: None,
        likes_count: None,
        favoritings_count: None,
        reposts_count: None,
        user_favorite: None,
        user_superlike: None,
        access: Some(Access::Playable),
        policy: None,
        publisher_metadata: None,
        user: User {
            id: 0,
            urn: String::new(),
            username: artist_display(track, lang),
            avatar_url: None,
            banner_url: None,
            permalink_url: None,
            verified: None,
            country_code: None,
            city: None,
            description: None,
            followers_count: None,
            followings_count: None,
            track_count: None,
            playlist_count: None,
            public_favorites_count: None,
            likes_count: None,
        },
        enrichment: None,
        highlight: None,
        videos: None,
        scd_meta: None,
    }
}

pub(crate) fn build_track_item(track: &StoredTrack, missing: bool, lang: Lang) -> LocalTrackItem {
    LocalTrackItem {
        id: track.id.clone(),
        urn: local_urn(&track.id),
        track: track_to_model(track, lang),
        artist: track.artist.clone(),
        album: track.album.clone(),
        album_artist: track.album_artist.clone(),
        genre: track.genre.clone(),
        year: track.year,
        track_number: track.track_number,
        duration_ms: track.duration_ms,
        bytes: track.bytes,
        modified_at: track.modified_at,
        added_at: track.added_at,
        format: file_extension_upper(&track.path),
        file_name: file_name_of(&track.path),
        missing,
    }
}

pub(crate) fn build_playlist_item(playlist: &StoredPlaylist, stored: &Stored) -> LocalPlaylistItem {
    let mut track_ids = Vec::with_capacity(playlist.track_ids.len());
    let mut track_urns = Vec::with_capacity(playlist.track_ids.len());
    let mut covers = Vec::with_capacity(PLAYLIST_COVERS);

    for id in &playlist.track_ids {
        let Some(track) = stored.tracks.get(id) else {
            continue;
        };
        track_ids.push(id.clone());
        track_urns.push(local_urn(id));
        if covers.len() < PLAYLIST_COVERS && track.cover.is_some() {
            let url = cover_url(id);
            if !covers.contains(&url) {
                covers.push(url);
            }
        }
    }

    LocalPlaylistItem {
        id: playlist.id.clone(),
        title: playlist.title.clone(),
        track_count: track_ids.len(),
        track_ids,
        track_urns,
        covers,
        created_at: playlist.created_at,
    }
}

pub(crate) fn build_library_view(
    stored: &Stored,
    missing: &std::collections::HashSet<String>,
) -> LocalLibraryView {
    let mut count = 0usize;
    let mut playable_count = 0usize;
    let mut missing_count = 0usize;
    let mut total_bytes = 0u64;
    let mut rail_urns = Vec::with_capacity(RAIL_PREVIEW);

    for id in &stored.order {
        let Some(track) = stored.tracks.get(id) else {
            continue;
        };
        count += 1;
        total_bytes = total_bytes.saturating_add(track.bytes);
        if missing.contains(id) {
            missing_count += 1;
        } else {
            playable_count += 1;
            if rail_urns.len() < RAIL_PREVIEW {
                rail_urns.push(local_urn(id));
            }
        }
    }

    let folders = build_folders(stored);
    let playlist_ids = stored.playlists.iter().map(|p| p.id.clone()).collect();

    LocalLibraryView {
        count,
        playable_count,
        missing_count,
        total_bytes,
        folders,
        playlist_ids,
        rail_urns,
    }
}

fn build_folders(stored: &Stored) -> Vec<LocalFolder> {
    let mut label_counts: HashMap<String, usize> = HashMap::new();
    let bases: Vec<String> = stored.folders.iter().map(|f| folder_leaf(f)).collect();
    for leaf in &bases {
        *label_counts.entry(leaf.to_lowercase()).or_insert(0) += 1;
    }

    stored
        .folders
        .iter()
        .zip(bases)
        .map(|(folder, leaf)| {
            let label = if label_counts.get(&leaf.to_lowercase()).copied().unwrap_or(0) > 1 {
                folder_two_segments(folder)
            } else {
                leaf
            };
            let track_count = stored
                .tracks
                .values()
                .filter(|track| under_folder(&track.path, folder))
                .count();
            LocalFolder {
                id: folder_id_for_path(folder),
                label,
                track_count,
            }
        })
        .collect()
}

fn folder_leaf(folder: &str) -> String {
    folder
        .split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(folder)
        .to_string()
}

fn folder_two_segments(folder: &str) -> String {
    let parts: Vec<&str> = folder
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [.., parent, leaf] => format!("{parent}/{leaf}"),
        [leaf] => (*leaf).to_string(),
        [] => folder.to_string(),
    }
}
