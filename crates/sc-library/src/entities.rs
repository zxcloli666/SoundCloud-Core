use std::collections::HashSet;

use sc_app::{Builder, Family};
use sc_model::{Playlist, Track, UserProfile};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::items::{HistoryEntry, Item, UserExtra};
use crate::merge::{merged, merged_track};

pub const TRACK_FAMILY: &str = "track:";
pub const USER_FAMILY: &str = "user:";
pub const PLAYLIST_FAMILY: &str = "playlist:";
pub const HISTORY_FAMILY: &str = "history:";
pub const USER_EXTRA_FAMILY: &str = "user_extra:";

#[derive(Clone)]
pub(crate) struct Entities {
    pub tracks: Family<Track>,
    pub users: Family<UserProfile>,
    pub playlists: Family<Playlist>,
    pub history: Family<HistoryEntry>,
    pub extras: Family<UserExtra>,
}

impl Entities {
    pub fn new(app: &mut Builder) -> Self {
        Self {
            tracks: app.family(TRACK_FAMILY),
            users: app.family(USER_FAMILY),
            playlists: app.family(PLAYLIST_FAMILY),
            history: app.family(HISTORY_FAMILY),
            extras: app.family(USER_EXTRA_FAMILY),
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
        }
    }

    pub fn put_track(&self, track: &Track) -> Track {
        upsert(&self.tracks, &track.urn, track, merged_track)
    }

    pub fn track(&self, urn: &str) -> Option<Track> {
        self.tracks.get(urn)
    }

    pub fn playlist(&self, urn: &str) -> Option<Playlist> {
        self.playlists.get(urn)
    }

    pub fn update_playlist(&self, urn: &str, change: impl FnOnce(&mut Playlist)) {
        self.playlists.update(urn, change);
    }

    pub fn update_user(&self, urn: &str, change: impl FnOnce(&mut UserProfile)) {
        self.users.update(urn, change);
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
    }

    pub fn release(&self, urns: &[String], live: &HashSet<String>) {
        for urn in urns.iter().filter(|urn| !live.contains(*urn)) {
            self.tracks.remove(urn);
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
