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
    pub fn start(&mut self, track: Arc<Track>, mut list: Tracks) -> Arc<Track> {
        let at = match list.iter().position(|item| item.urn == track.urn) {
            Some(at) => at,
            None => {
                list.insert(0, track);
                0
            }
        };
        self.original = self.shuffle.then(|| list.clone());
        if self.shuffle {
            self.tracks = shuffled_after(list, at);
            self.index = Some(0);
        } else {
            self.tracks = list;
            self.index = Some(at);
        }
        self.detached = false;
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
        self.cursor = None;
        self.touch();
    }

    pub fn add(&mut self, list: Tracks, origin: Option<QueueOrigin>) {
        if list.is_empty() {
            return;
        }
        self.mark(&list, origin);
        if let Some(original) = &mut self.original {
            original.extend(list.iter().cloned());
        }
        match self.next_slot() {
            Some(slot) if self.shuffle => {
                let from = (slot + self.queued_next()).min(self.tracks.len());
                for track in list {
                    let at = from + fastrand::usize(..=self.tracks.len() - from);
                    self.tracks.insert(at, track);
                }
            }
            _ => self.tracks.extend(list),
        }
        self.touch();
    }

    pub fn add_next(&mut self, list: Tracks) {
        if list.is_empty() {
            return;
        }
        let queued = self.queued_next();
        let at = (self.next_slot().unwrap_or(0) + queued).min(self.tracks.len());
        self.mark(&list, Some(QueueOrigin::Added));
        if let Some(original) = &mut self.original {
            original.extend(list.iter().cloned());
        }
        self.cursor = Some(Cursor {
            index: self.here(),
            count: queued + list.len(),
        });
        self.tracks.splice(at..at, list);
        self.touch();
    }

    pub fn add_end(&mut self, list: Tracks) {
        if list.is_empty() {
            return;
        }
        self.mark(&list, Some(QueueOrigin::Added));
        if let Some(original) = &mut self.original {
            original.extend(list.iter().cloned());
        }
        self.tracks.extend(list);
        self.touch();
    }

    pub fn set_origin(&mut self, urn: &str, origin: Option<QueueOrigin>) -> bool {
        if self.origins.get(urn).copied() == origin {
            return false;
        }
        match origin {
            Some(origin) => self.origins.insert(urn.to_owned(), origin),
            None => self.origins.remove(urn),
        };
        self.touch();
        true
    }

    pub fn remove(&mut self, at: usize) -> bool {
        if at >= self.tracks.len() {
            return false;
        }
        let removed = self.tracks.remove(at);
        match self.index {
            Some(index) if at < index => self.index = Some(index - 1),
            Some(index) if at == index => self.detached = true,
            _ => {}
        }
        if self.tracks.is_empty() {
            self.index = None;
            self.detached = false;
        }
        if let Some(original) = &mut self.original
            && let Some(found) = original.iter().position(|item| item.urn == removed.urn)
        {
            original.remove(found);
        }
        self.cursor = None;
        self.touch();
        true
    }

    pub fn move_track(&mut self, from: usize, to: usize) -> bool {
        let len = self.tracks.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let track = self.tracks.remove(from);
        self.tracks.insert(to, track);
        self.index = self.index.map(|index| {
            if index == from {
                to
            } else if from < index && to >= index {
                index - 1
            } else if from > index && to <= index {
                index + 1
            } else {
                index
            }
        });
        self.cursor = None;
        self.touch();
        true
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

    pub fn forward(&self, wrap: bool, skip: &dyn Fn(&Track) -> bool) -> (Option<usize>, Tracks) {
        let len = self.tracks.len();
        let mut at = self.next_slot().unwrap_or(0);
        let mut skipped = Vec::new();
        for _ in 0..len {
            if at >= len {
                if !wrap {
                    break;
                }
                at = 0;
            }
            let track = &self.tracks[at];
            if !skip(track) {
                return (Some(at), skipped);
            }
            skipped.push(track.clone());
            at += 1;
        }
        (None, skipped)
    }

    pub fn backward(&self, skip: &dyn Fn(&Track) -> bool) -> (Option<usize>, Tracks) {
        let mut skipped = Vec::new();
        let before = self.index.unwrap_or(0).min(self.tracks.len());
        for at in (0..before).rev() {
            let track = &self.tracks[at];
            if !skip(track) {
                return (Some(at), skipped);
            }
            skipped.push(track.clone());
        }
        (None, skipped)
    }

    pub fn queued_next(&self) -> usize {
        match self.cursor {
            Some(cursor) if self.here() >= cursor.index => cursor
                .count
                .saturating_sub((self.here() - cursor.index) as usize),
            _ => 0,
        }
    }

    pub fn remaining(&self) -> usize {
        let from = self.next_slot().unwrap_or(0);
        self.tracks.len().saturating_sub(from)
    }

    pub fn contains(&self, urn: &str) -> bool {
        self.tracks.iter().any(|track| track.urn == urn)
    }

    pub fn next_slot(&self) -> Option<usize> {
        self.index
            .map(|index| if self.detached { index } else { index + 1 })
    }

    fn here(&self) -> i64 {
        self.index.map_or(-1, |index| index as i64)
    }

    fn mark(&mut self, list: &[Arc<Track>], origin: Option<QueueOrigin>) {
        let Some(origin) = origin else {
            return;
        };
        for track in list {
            self.origins.insert(track.urn.clone(), origin);
        }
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
