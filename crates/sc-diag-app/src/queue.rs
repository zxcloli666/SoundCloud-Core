use std::path::{Path, PathBuf};

use sc_diag::diag::{ErrorEntry, MAX_EVENTS};
use serde::{Deserialize, Serialize};

use crate::fs::write_atomic;

pub const QUEUE_FILE: &str = "diag_queue.json";
pub const QUEUE_CAPACITY: usize = 200;
pub const MAX_PER_POST: usize = MAX_EVENTS;
pub const FLUSH_AT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    Rejected,
    Failed,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    items: Vec<ErrorEntry>,
    in_flight: Vec<ErrorEntry>,
}

pub struct Queue {
    path: PathBuf,
    enabled: bool,
    items: Vec<ErrorEntry>,
    in_flight: Vec<ErrorEntry>,
}

impl Queue {
    pub fn load(dir: &Path, enabled: bool) -> Self {
        let path = dir.join(QUEUE_FILE);
        if !enabled {
            let mut queue = Self {
                path,
                enabled: false,
                items: Vec::new(),
                in_flight: Vec::new(),
            };
            if queue.path.exists() {
                queue.clear();
            }
            return queue;
        }
        let stored: Stored = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let had_in_flight = !stored.in_flight.is_empty();
        let mut queue = Self {
            path,
            enabled: true,
            items: stored.items,
            in_flight: stored.in_flight,
        };
        queue.return_in_flight();
        if had_in_flight {
            queue.save();
        }
        queue
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.clear();
        }
    }

    pub fn push(&mut self, entry: ErrorEntry) -> usize {
        if !self.enabled {
            return 0;
        }
        if let Some(known) = self
            .items
            .iter_mut()
            .find(|known| known.fingerprint == entry.fingerprint)
        {
            known.count = known.count.saturating_add(entry.count);
            known.at = entry.at;
        } else {
            if self.items.len() >= QUEUE_CAPACITY {
                self.items.remove(0);
            }
            self.items.push(entry);
        }
        self.save();
        self.items.len()
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.in_flight.clear();
        self.save();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn in_flight_len(&self) -> usize {
        self.in_flight.len()
    }

    pub fn next_batch(&mut self) -> Vec<ErrorEntry> {
        if !self.enabled || !self.in_flight.is_empty() || self.items.is_empty() {
            return Vec::new();
        }
        let take = self.items.len().min(MAX_PER_POST);
        self.in_flight = self.items.drain(..take).collect();
        self.save();
        self.in_flight.clone()
    }

    pub fn settle(&mut self, delivery: Delivery) {
        match delivery {
            Delivery::Sent | Delivery::Rejected => self.in_flight.clear(),
            Delivery::Failed => self.return_in_flight(),
        }
        self.save();
    }

    fn return_in_flight(&mut self) {
        let mut older = Vec::new();
        for entry in std::mem::take(&mut self.in_flight) {
            match self
                .items
                .iter_mut()
                .find(|known| known.fingerprint == entry.fingerprint)
            {
                Some(known) => known.count = known.count.saturating_add(entry.count),
                None => older.push(entry),
            }
        }
        older.append(&mut self.items);
        self.items = older;
        let extra = self.items.len().saturating_sub(QUEUE_CAPACITY);
        self.items.drain(..extra);
    }

    fn save(&self) {
        let stored = Stored {
            items: self.items.clone(),
            in_flight: self.in_flight.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&stored) {
            let _ = write_atomic(&self.path, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use sc_diag::diag::ErrorKind;
    use tempfile::TempDir;

    use super::*;

    fn entry(fingerprint: &str) -> ErrorEntry {
        ErrorEntry {
            at: "2026-10-29T10:00:00.000Z".into(),
            kind: ErrorKind::Render,
            message: "m".into(),
            stack: None,
            component_stack: None,
            trace: None,
            fingerprint: fingerprint.into(),
            count: 1,
            context: BTreeMap::new(),
        }
    }

    #[test]
    fn dedupes_caps_batches_and_persists() {
        let dir = TempDir::new().unwrap();
        let mut queue = Queue::load(dir.path(), true);
        queue.push(entry("0000000000000001"));
        queue.push(entry("0000000000000001"));
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.items[0].count, 2);
        for number in 0..(QUEUE_CAPACITY + 20) {
            queue.push(entry(&format!("{number:016x}")));
        }
        assert_eq!(queue.len(), QUEUE_CAPACITY);
        assert_eq!(Queue::load(dir.path(), true).len(), QUEUE_CAPACITY);
        assert_eq!(queue.next_batch().len(), MAX_PER_POST);
    }

    #[test]
    fn restores_in_flight_on_crash_and_merges_counts() {
        let dir = TempDir::new().unwrap();
        let mut queue = Queue::load(dir.path(), true);
        queue.push(entry("000000000000000a"));
        queue.push(entry("000000000000000b"));
        assert_eq!(queue.next_batch().len(), 2);
        queue.push(entry("000000000000000a"));
        queue.push(entry("000000000000000c"));
        let restored = Queue::load(dir.path(), true);
        assert_eq!(restored.len(), 3);
        assert_eq!(restored.in_flight_len(), 0);
        let a = restored
            .items
            .iter()
            .find(|item| item.fingerprint == "000000000000000a")
            .unwrap();
        assert_eq!(a.count, 2);
    }

    #[test]
    fn disabling_clears_file_and_blocks_pushes() {
        let dir = TempDir::new().unwrap();
        let mut queue = Queue::load(dir.path(), true);
        queue.push(entry("000000000000000a"));
        assert_eq!(queue.len(), 1);
        queue.set_enabled(false);
        assert_eq!(queue.len(), 0);
        assert_eq!(queue.push(entry("000000000000000b")), 0);
        assert_eq!(Queue::load(dir.path(), true).len(), 0);
    }
}
