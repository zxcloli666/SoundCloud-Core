use std::collections::HashSet;

use sc_app::{Builder, Family};
use sc_model::display::{TrackDisplay, track_display};
use sc_model::{Comment, Playlist, Track, UserProfile};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::edits::rating::{TrackRating, rating_of};
use crate::items::{HistoryEntry, Item, UserExtra};
use crate::merge::{merged, merged_track};
use crate::pages::{CatalogAlbum, CatalogArtist};

pub const TRACK_FAMILY: &str = "track:";
pub const USER_FAMILY: &str = "user:";
pub const PLAYLIST_FAMILY: &str = "playlist:";
pub const HISTORY_FAMILY: &str = "history:";
pub const USER_EXTRA_FAMILY: &str = "user_extra:";
pub const COMMENT_FAMILY: &str = "comment:";
pub const RATING_FAMILY: &str = "rating:";
pub const CATALOG_ARTIST_FAMILY: &str = "catalog_artist:";
pub const CATALOG_ALBUM_FAMILY: &str = "catalog_album:";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TrackEntity {
    #[serde(flatten)]
    #[ts(flatten)]
    pub track: Track,
    pub display: TrackDisplay,
}

impl TrackEntity {
    pub fn from_track(track: Track) -> Self {
        let display = track_display(&track);
        Self { track, display }
    }
}

#[derive(Clone)]
pub(crate) struct Entities {
    pub tracks: Family<TrackEntity>,
    pub users: Family<UserProfile>,
    pub playlists: Family<Playlist>,
    pub history: Family<HistoryEntry>,
    pub extras: Family<UserExtra>,
    pub comments: Family<Comment>,
    pub ratings: Family<TrackRating>,
    pub artists: Family<CatalogArtist>,
    pub albums: Family<CatalogAlbum>,
}

impl Entities {
    pub fn new(app: &mut Builder) -> Self {
        Self {
            tracks: app.family(TRACK_FAMILY),
            users: app.family(USER_FAMILY),
            playlists: app.family(PLAYLIST_FAMILY),
            history: app.family(HISTORY_FAMILY),
            extras: app.family(USER_EXTRA_FAMILY),
            comments: app.family(COMMENT_FAMILY),
            ratings: app.family(RATING_FAMILY),
            artists: app.family(CATALOG_ARTIST_FAMILY),
            albums: app.family(CATALOG_ALBUM_FAMILY),
        }
    }

    pub fn put(&self, item: &Item) {
        match item {
            Item::Track(track) => {
                self.put_track(track);
            }
            Item::User(user) => {
                upsert(&self.users, &user.user.urn, user, merged);
            }
            Item::Playlist(playlist) => {
                upsert(&self.playlists, &playlist.urn, playlist, merged);
            }
            Item::History(entry) => replace(&self.history, &entry.id, entry),
            Item::Extra(urn, extra) => replace(&self.extras, urn, extra),
            Item::Comment(comment) => replace(&self.comments, &comment.urn, comment),
            Item::Urn(_) => {}
            Item::CatalogArtist(artist) => replace(&self.artists, &artist.id, artist),
            Item::CatalogAlbum(album) => replace(&self.albums, &album.id, album),
        }
    }

    pub fn put_track(&self, track: &Track) -> Track {
        let next = match self.tracks.get(&track.urn) {
            Some(known) => merged_track(&known.track, track),
            None => track.clone(),
        };
        self.set_track_if_changed(&track.urn, next)
    }

    pub fn set_track_if_changed(&self, urn: &str, next: Track) -> Track {
        let entity = TrackEntity::from_track(next.clone());
        if self
            .tracks
            .read(urn, |known| *known != entity)
            .unwrap_or(true)
        {
            self.tracks.set(urn, entity);
        }
        match &next.scd_meta {
            Some(meta) => replace(&self.ratings, urn, &rating_of(meta)),
            None => {
                self.ratings.remove(urn);
            }
        }
        next
    }

    pub fn track(&self, urn: &str) -> Option<Track> {
        self.tracks.read(urn, |entity| entity.track.clone())
    }

    pub fn update_track(&self, urn: &str, change: impl FnOnce(&mut Track)) {
        self.tracks.update(urn, |entity| {
            change(&mut entity.track);
            entity.display = track_display(&entity.track);
        });
    }

    pub fn playlist(&self, urn: &str) -> Option<Playlist> {
        self.playlists.get(urn)
    }

    pub fn update_playlist(&self, urn: &str, change: impl FnOnce(&mut Playlist)) {
        self.playlists.update(urn, change);
    }

    pub fn set_playlist_if_changed(&self, urn: &str, next: Playlist) {
        if self
            .playlists
            .read(urn, |known| *known != next)
            .unwrap_or(true)
        {
            self.playlists.set(urn, next);
        }
    }

    pub fn user(&self, urn: &str) -> Option<UserProfile> {
        self.users.get(urn)
    }

    pub fn update_user(&self, urn: &str, change: impl FnOnce(&mut UserProfile)) {
        self.users.update(urn, change);
    }

    pub fn set_user_if_changed(&self, urn: &str, next: UserProfile) {
        if self.users.read(urn, |known| *known != next).unwrap_or(true) {
            self.users.set(urn, next);
        }
    }

    pub fn put_user(&self, user: &UserProfile) {
        upsert(&self.users, &user.user.urn, user, merged);
    }

    pub fn sweep(&self, live: &HashSet<String>) -> usize {
        drop_dead(&self.tracks, live)
            + drop_dead(&self.users, live)
            + drop_dead(&self.playlists, live)
            + drop_dead(&self.history, live)
            + drop_dead(&self.extras, live)
            + drop_dead(&self.comments, live)
            + drop_dead(&self.ratings, live)
            + drop_dead(&self.artists, live)
            + drop_dead(&self.albums, live)
    }

    pub fn release(&self, urns: &[String], live: &HashSet<String>) {
        for urn in urns.iter().filter(|urn| !live.contains(*urn)) {
            self.tracks.remove(urn);
            self.ratings.remove(urn);
        }
    }
}

fn upsert<T>(family: &Family<T>, id: &str, fresh: &T, merge: impl Fn(&T, &T) -> T) -> T
where
    T: Serialize + DeserializeOwned + Clone + PartialEq,
{
    match family.get(id) {
        Some(known) => {
            let next = merge(&known, fresh);
            if next != known {
                family.set(id, next.clone());
            }
            next
        }
        None => {
            family.set(id, fresh.clone());
            fresh.clone()
        }
    }
}

fn replace<T: Serialize + Clone + PartialEq>(family: &Family<T>, id: &str, fresh: &T) {
    if family.read(id, |known| known != fresh).unwrap_or(true) {
        family.set(id, fresh.clone());
    }
}

fn drop_dead<T: Serialize>(family: &Family<T>, live: &HashSet<String>) -> usize {
    let dead: Vec<String> = family
        .ids()
        .into_iter()
        .filter(|id| !live.contains(id))
        .collect();
    for id in &dead {
        family.remove(id);
    }
    dead.len()
}
