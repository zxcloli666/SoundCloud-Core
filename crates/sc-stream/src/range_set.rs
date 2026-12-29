#[derive(Debug, Default, Clone)]
pub struct RangeSet {
    ranges: Vec<(u64, u64)>,
}

impl RangeSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        let mut new_start = start;
        let mut new_end = end;
        let mut merged = Vec::with_capacity(self.ranges.len() + 1);
        let mut inserted = false;

        for &(s, e) in &self.ranges {
            if e < new_start {
                merged.push((s, e));
            } else if new_end < s {
                if !inserted {
                    merged.push((new_start, new_end));
                    inserted = true;
                }
                merged.push((s, e));
            } else {
                new_start = new_start.min(s);
                new_end = new_end.max(e);
            }
        }
        if !inserted {
            merged.push((new_start, new_end));
        }
        self.ranges = merged;
    }

    pub fn available_from(&self, offset: u64) -> u64 {
        for &(s, e) in &self.ranges {
            if offset >= s && offset < e {
                return e - offset;
            }
            if s > offset {
                break;
            }
        }
        0
    }

    pub fn next_gap(&self, from: u64, limit: u64) -> Option<(u64, u64)> {
        if from >= limit {
            return None;
        }
        let mut cursor = from;
        for &(s, e) in &self.ranges {
            if e <= cursor {
                continue;
            }
            if s > cursor {
                return Some((cursor, s.min(limit)));
            }
            cursor = e.min(limit);
            if cursor >= limit {
                return None;
            }
        }
        if cursor < limit {
            Some((cursor, limit))
        } else {
            None
        }
    }

    pub fn is_complete(&self, total_len: u64) -> bool {
        total_len == 0 || self.available_from(0) >= total_len
    }

    pub fn covered_bytes(&self) -> u64 {
        self.ranges.iter().map(|&(s, e)| e - s).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_and_finds_gaps() {
        let mut set = RangeSet::new();
        set.insert(0, 100);
        set.insert(200, 300);
        assert_eq!(set.available_from(0), 100);
        assert_eq!(set.available_from(50), 50);
        assert_eq!(set.available_from(100), 0);
        assert_eq!(set.next_gap(0, 400), Some((100, 200)));
        assert_eq!(set.next_gap(250, 400), Some((300, 400)));

        set.insert(100, 200);
        assert_eq!(set.available_from(0), 300);
        assert_eq!(set.next_gap(0, 400), Some((300, 400)));
        assert!(!set.is_complete(400));

        set.insert(250, 400);
        assert!(set.is_complete(400));
        assert_eq!(set.covered_bytes(), 400);
    }
}
