use std::time::{Duration, Instant};

use sc_model::{Playlist, Sharing, Track};

use crate::edits::{Edits, Visibility};
use crate::library::Library;

const EDIT_GUARD: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
struct Guarded<T> {
    value: T,
    confirmed_at: Instant,
    until: Instant,
}

impl<T> Guarded<T> {
    fn new(value: T) -> Self {
        let now = Instant::now();
        Self {
            value,
            confirmed_at: now,
            until: now + EDIT_GUARD,
        }
    }

    fn active(&self, now: Instant, started_at: Instant) -> bool {
        now < self.until || started_at < self.confirmed_at
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PlaylistGuard {
    title: Option<Guarded<String>>,
    description: Option<Guarded<Option<String>>>,
    sharing: Option<Guarded<String>>,
    track_count: Option<Guarded<u32>>,
    tracks: Option<Guarded<Vec<String>>>,
}

impl PlaylistGuard {
    fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.sharing.is_none()
            && self.track_count.is_none()
            && self.tracks.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TrackGuard {
    title: Option<Guarded<String>>,
    description: Option<Guarded<String>>,
    genre: Option<Guarded<String>>,
    tag_list: Option<Guarded<String>>,
    sharing: Option<Guarded<Sharing>>,
    comment_count: Option<Guarded<u32>>,
}

impl TrackGuard {
    fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.genre.is_none()
            && self.tag_list.is_none()
            && self.sharing.is_none()
            && self.comment_count.is_none()
    }
}

impl Library {
    pub(crate) fn guard_track_details(
        &self,
        track: &str,
        title: String,
        description: String,
        genre: String,
        tag_list: String,
    ) {
        let mut edits = self.edits();
        let entry = edits.track_guards.entry(track.to_string()).or_default();
        entry.title = Some(Guarded::new(title));
        entry.description = Some(Guarded::new(description));
        entry.genre = Some(Guarded::new(genre));
        entry.tag_list = Some(Guarded::new(tag_list));
    }

    pub(crate) fn guard_track_sharing(&self, track: &str, sharing: Sharing) {
        let mut edits = self.edits();
        let entry = edits.track_guards.entry(track.to_string()).or_default();
        entry.sharing = Some(Guarded::new(sharing));
    }

    pub(crate) fn adjust_track_comment_count(&self, track: &str, up: bool) {
        let mut edits = self.edits();
        let mut next = None;
        self.0.entities.update_track(track, |entity| {
            let count = entity.comment_count.unwrap_or_default();
            let updated = if up {
                count + 1
            } else {
                count.saturating_sub(1)
            };
            entity.comment_count = Some(updated);
            next = Some(updated);
        });
        if let Some(count) = next {
            let entry = edits.track_guards.entry(track.to_string()).or_default();
            entry.comment_count = Some(Guarded::new(count));
        }
    }

    pub(crate) fn drop_track_guard(&self, track: &str) {
        self.edits().track_guards.remove(track);
    }

    pub(crate) fn put_track(&self, fresh: &Track, started_at: Instant) -> Track {
        let mut edits = self.edits();
        let mut next = match self.0.entities.track(&fresh.urn) {
            Some(known) => crate::merge::merged_track(&known, fresh),
            None => fresh.clone(),
        };
        apply_track_guard(&mut edits, &fresh.urn, started_at, &mut next);
        self.0.entities.set_track_if_changed(&fresh.urn, next)
    }

    pub(crate) fn guard_playlist_details(
        &self,
        playlist: &str,
        title: String,
        description: Option<String>,
    ) {
        let mut edits = self.edits();
        let entry = edits
            .playlist_guards
            .entry(playlist.to_string())
            .or_default();
        entry.title = Some(Guarded::new(title));
        entry.description = Some(Guarded::new(description));
    }

    pub(crate) fn guard_playlist_sharing(&self, playlist: &str, sharing: Visibility) {
        let mut edits = self.edits();
        let entry = edits
            .playlist_guards
            .entry(playlist.to_string())
            .or_default();
        entry.sharing = Some(Guarded::new(sharing.word().to_string()));
    }

    pub(crate) fn guard_playlist_track_count(&self, playlist: &str, count: u32) {
        let mut edits = self.edits();
        let entry = edits
            .playlist_guards
            .entry(playlist.to_string())
            .or_default();
        entry.track_count = Some(Guarded::new(count));
    }

    pub(crate) fn guard_playlist_tracks(&self, playlist: &str, tracks: Vec<String>) {
        let mut edits = self.edits();
        let entry = edits
            .playlist_guards
            .entry(playlist.to_string())
            .or_default();
        entry.tracks = Some(Guarded::new(tracks));
    }

    pub(crate) fn drop_playlist_guard(&self, playlist: &str) {
        self.edits().playlist_guards.remove(playlist);
    }

    pub(crate) fn put_playlist(&self, fresh: &Playlist, started_at: Instant) {
        let mut fresh = fresh.clone();
        fresh.borrow_track_cover();
        let urn = fresh.urn.clone();
        let mut edits = self.edits();
        let mut next = match self.0.entities.playlist(&urn) {
            Some(known) => crate::merge::merged(&known, &fresh),
            None => fresh,
        };
        apply_playlist_guard(&mut edits, &urn, started_at, &mut next);
        self.0.entities.set_playlist_if_changed(&urn, next);
    }

    pub(crate) fn apply_playlist_tracks_guard(
        &self,
        urn: &str,
        started_at: Instant,
        items: &mut Vec<String>,
    ) {
        let now = Instant::now();
        let mut edits = self.edits();
        if let Some(pending) = edits.orders.get(urn) {
            *items = pending.tracks.clone();
            return;
        }
        let Some(guard) = edits.playlist_guards.get_mut(urn) else {
            return;
        };
        if let Some(expected) = &guard.tracks {
            if !expected.active(now, started_at) {
                guard.tracks = None;
            } else if *items == expected.value {
                if started_at >= expected.confirmed_at {
                    guard.tracks = None;
                }
            } else {
                *items = expected.value.clone();
            }
        }
        if guard.is_empty() {
            edits.playlist_guards.remove(urn);
        }
    }
}

fn apply_track_guard(edits: &mut Edits, urn: &str, started_at: Instant, track: &mut Track) {
    let now = Instant::now();
    let Some(guard) = edits.track_guards.get_mut(urn) else {
        return;
    };
    apply_field(&mut guard.title, now, started_at, |v| {
        track.title = v.clone();
    });
    apply_field(&mut guard.description, now, started_at, |v| {
        track.description = Some(v.clone());
    });
    apply_field(&mut guard.genre, now, started_at, |v| {
        track.genre = Some(v.clone());
    });
    apply_field(&mut guard.tag_list, now, started_at, |v| {
        track.tag_list = Some(v.clone());
    });
    apply_field(&mut guard.sharing, now, started_at, |v| {
        track.sharing = Some(*v);
    });
    apply_field(&mut guard.comment_count, now, started_at, |v| {
        track.comment_count = Some(*v);
    });
    if guard.is_empty() {
        edits.track_guards.remove(urn);
    }
}

fn apply_playlist_guard(
    edits: &mut Edits,
    urn: &str,
    started_at: Instant,
    playlist: &mut Playlist,
) {
    let now = Instant::now();
    let Some(guard) = edits.playlist_guards.get_mut(urn) else {
        return;
    };
    apply_field(&mut guard.title, now, started_at, |v| {
        playlist.title = v.clone();
    });
    apply_field(&mut guard.description, now, started_at, |v| {
        playlist.description = v.clone();
    });
    apply_field(&mut guard.sharing, now, started_at, |v| {
        playlist.sharing = Some(v.clone());
    });
    apply_field(&mut guard.track_count, now, started_at, |v| {
        playlist.track_count = *v;
    });
    if guard.is_empty() {
        edits.playlist_guards.remove(urn);
    }
}

fn apply_field<T>(
    slot: &mut Option<Guarded<T>>,
    now: Instant,
    started_at: Instant,
    apply: impl FnOnce(&T),
) {
    if let Some(expected) = slot {
        if !expected.active(now, started_at) {
            *slot = None;
        } else {
            apply(&expected.value);
        }
    }
}
