use sc_model::Track;

use super::{Queue, Tracks};

impl Queue {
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

    pub(super) fn here(&self) -> i64 {
        self.index.map_or(-1, |index| index as i64)
    }
}
