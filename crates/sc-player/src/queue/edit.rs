use std::sync::Arc;

use sc_model::Track;

use crate::types::QueueOrigin;

use super::{Cursor, Queue, Tracks};

impl Queue {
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
        self.reordered = true;
        let track = self.tracks.remove(from);
        self.tracks.insert(to, track);
        self.index = self.index.map(|index| {
            if !self.detached && index == from {
                to
            } else if from < index && to >= index {
                index - 1
            } else if (from > index && to <= index && !self.detached)
                || (from >= index && to < index && self.detached)
            {
                index + 1
            } else {
                index
            }
        });
        self.cursor = None;
        self.touch();
        true
    }

    fn mark(&mut self, list: &[Arc<Track>], origin: Option<QueueOrigin>) {
        let Some(origin) = origin else {
            return;
        };
        for track in list {
            self.origins.insert(track.urn.clone(), origin);
        }
    }
}
