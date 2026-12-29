mod edit;
mod nav;

use std::collections::HashMap;
use std::mem;
use std::sync::Arc;

use sc_model::Track;

use crate::types::{QueueContext, QueueOrigin, RepeatMode};

pub(crate) type Tracks = Vec<Arc<Track>>;

#[derive(Clone, Default)]
pub(crate) struct Queue {
    pub tracks: Tracks,
    pub original: Option<Tracks>,
    pub index: Option<usize>,
    pub detached: bool,
    pub origins: HashMap<String, QueueOrigin>,
    pub context: Option<QueueContext>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub cursor: Option<Cursor>,
    pub rev: u64,
    pub reordered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cursor {
    pub index: i64,
    pub count: usize,
}

pub(crate) struct Cleared {
    tracks: Tracks,
    original: Option<Tracks>,
    origins: HashMap<String, QueueOrigin>,
    index: Option<usize>,
    detached: bool,
    current: Option<String>,
}

impl Queue {
    pub fn start(&mut self, track: Arc<Track>, list: Tracks) -> Arc<Track> {
        self.start_from(track, list, false)
    }

    pub fn start_shelf(&mut self, track: Arc<Track>, list: Tracks) -> Arc<Track> {
        self.start_from(track, list, true)
    }

    fn start_from(&mut self, track: Arc<Track>, mut list: Tracks, keep_prefix: bool) -> Arc<Track> {
        let at = match list.iter().position(|item| item.urn == track.urn) {
            Some(at) => at,
            None => {
                list.insert(0, track);
                0
            }
        };
        self.original = self.shuffle.then(|| list.clone());
        if self.shuffle && !keep_prefix {
            self.tracks = shuffled_after(list, at);
            self.index = Some(0);
        } else {
            if self.shuffle
                && let Some(upcoming) = list.get_mut(at + 1..)
            {
                fastrand::shuffle(upcoming);
            }
            self.tracks = list;
            self.index = Some(at);
        }
        self.detached = false;
        self.reordered = false;
        self.origins.clear();
        self.context = None;
        self.cursor = None;
        self.touch();
        self.tracks[self.index.unwrap_or(0)].clone()
    }

    pub fn append_and_jump(&mut self, track: Arc<Track>) -> Arc<Track> {
        self.tracks.push(track.clone());
        if let Some(original) = &mut self.original {
            original.push(track.clone());
        }
        self.jump(self.tracks.len() - 1);
        track
    }

    pub fn jump(&mut self, index: usize) {
        self.index = Some(index);
        self.detached = false;
        self.touch();
    }

    pub fn set(&mut self, list: Tracks, current: Option<&str>) {
        let at = current.and_then(|urn| list.iter().position(|item| item.urn == urn));
        self.original = self.shuffle.then(|| list.clone());
        match at {
            Some(at) if self.shuffle => {
                self.tracks = shuffled_after(list, at);
                self.index = Some(0);
            }
            _ => {
                self.tracks = list;
                self.index = at;
            }
        }
        self.detached = false;
        self.reordered = true;
        self.cursor = None;
        self.touch();
    }

    pub fn clear(&mut self, current: Option<&str>) -> Option<Cleared> {
        if self.tracks.is_empty() {
            return None;
        }
        let cleared = Cleared {
            tracks: mem::take(&mut self.tracks),
            original: self.original.take(),
            origins: mem::take(&mut self.origins),
            index: self.index.take(),
            detached: mem::replace(&mut self.detached, false),
            current: current.map(str::to_owned),
        };
        self.cursor = None;
        self.touch();
        Some(cleared)
    }

    pub fn restore(&mut self, cleared: Cleared, current: Option<&str>) {
        let same = cleared.current.as_deref() == current;
        self.index = if same {
            cleared.index
        } else {
            current.and_then(|urn| cleared.tracks.iter().position(|item| item.urn == urn))
        };
        self.detached = same && cleared.detached;
        self.tracks = cleared.tracks;
        self.original = cleared.original;
        self.origins = cleared.origins;
        self.cursor = None;
        self.touch();
    }

    pub fn toggle_shuffle(&mut self, current: Option<&str>) {
        if self.shuffle {
            self.unshuffle(current);
        } else {
            self.original = Some(self.tracks.clone());
            let from = self.next_slot().unwrap_or(0).min(self.tracks.len());
            fastrand::shuffle(&mut self.tracks[from..]);
            self.shuffle = true;
        }
        self.cursor = None;
        self.touch();
    }

    fn unshuffle(&mut self, current: Option<&str>) {
        self.shuffle = false;
        let Some(original) = self.original.take() else {
            return;
        };
        if current.is_none() {
            return;
        }
        let anchor = if self.detached {
            self.index
                .and_then(|index| self.tracks.get(index))
                .map(|track| track.urn.clone())
        } else {
            current.map(str::to_owned)
        };
        self.index = anchor.and_then(|urn| original.iter().position(|item| item.urn == urn));
        self.detached &= self.index.is_some();
        self.tracks = original;
    }

    pub fn touch(&mut self) {
        self.rev += 1;
    }
}

fn shuffled_after(mut list: Tracks, at: usize) -> Tracks {
    let first = list.remove(at);
    fastrand::shuffle(&mut list);
    list.insert(0, first);
    list
}
