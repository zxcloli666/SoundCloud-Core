use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

pub(crate) trait Metered {
    fn heap_bytes(&self) -> usize;
}

impl Metered for () {
    fn heap_bytes(&self) -> usize {
        0
    }
}

impl Metered for String {
    fn heap_bytes(&self) -> usize {
        self.len()
    }
}

impl Metered for (String, Duration) {
    fn heap_bytes(&self) -> usize {
        self.0.len()
    }
}

pub(crate) struct AgedMap<V> {
    entries: HashMap<String, (V, Instant)>,
    bytes: usize,
    max_bytes: usize,
    ttl: Option<Duration>,
}

impl<V: Metered> AgedMap<V> {
    pub(crate) fn new(max_bytes: usize, ttl: Option<Duration>) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            max_bytes,
            ttl,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub(crate) fn get(&self, key: &str) -> Option<(&V, Instant)> {
        self.entries.get(key).map(|(v, at)| (v, *at))
    }

    pub(crate) fn get_fresh_touch(&mut self, key: &str, now: Instant) -> Option<&V> {
        let expired = self.ttl.is_some_and(|ttl| {
            self.entries
                .get(key)
                .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= ttl)
        });
        if expired {
            self.remove(key);
            return None;
        }
        let (value, at) = self.entries.get_mut(key)?;
        *at = now;
        Some(value)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = (&V, Instant)> {
        self.entries.values().map(|(v, at)| (v, *at))
    }

    pub(crate) fn remove(&mut self, key: &str) -> Option<V> {
        let (value, _) = self.entries.remove(key)?;
        self.bytes = self.bytes.saturating_sub(entry_bytes(key, &value));
        Some(value)
    }

    pub(crate) fn insert(&mut self, key: String, value: V, now: Instant) {
        self.insert_keeping(key, value, now, |_, _| false);
    }

    pub(crate) fn insert_keeping(
        &mut self,
        key: String,
        value: V,
        now: Instant,
        mut keep: impl FnMut(&str, &V) -> bool,
    ) {
        let size = entry_bytes(&key, &value);
        let protected = keep(&key, &value);
        if size > self.max_bytes && !protected {
            return;
        }
        if let Some((old, _)) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(entry_bytes(&key, &old));
        }
        if self.bytes.saturating_add(size) > self.max_bytes {
            self.drop_expired(now, &mut keep);
        }
        if self.bytes.saturating_add(size) > self.max_bytes {
            self.trim_oldest(size, &mut keep);
        }
        self.entries.insert(key, (value, now));
        self.bytes = self.bytes.saturating_add(size);
    }

    pub(crate) fn sweep(&mut self, now: Instant) {
        self.sweep_keeping(now, |_, _| false);
    }

    pub(crate) fn sweep_keeping(&mut self, now: Instant, mut keep: impl FnMut(&str, &V) -> bool) {
        self.drop_expired(now, &mut keep);
        if self.bytes > self.max_bytes {
            self.trim_oldest(0, &mut keep);
        }
        self.shrink_if_sparse();
    }

    pub(crate) fn retain(&mut self, mut pred: impl FnMut(&str, &V, Instant) -> bool) {
        self.entries.retain(|key, (value, at)| {
            if pred(key, value, *at) {
                true
            } else {
                self.bytes = self.bytes.saturating_sub(entry_bytes(key, value));
                false
            }
        });
        self.shrink_if_sparse();
    }

    fn drop_expired(&mut self, now: Instant, keep: &mut impl FnMut(&str, &V) -> bool) {
        let Some(ttl) = self.ttl else {
            return;
        };
        self.entries.retain(|key, (value, at)| {
            if keep(key, value) || now.saturating_duration_since(*at) < ttl {
                true
            } else {
                self.bytes = self.bytes.saturating_sub(entry_bytes(key, value));
                false
            }
        });
    }

    fn trim_oldest(&mut self, incoming: usize, keep: &mut impl FnMut(&str, &V) -> bool) {
        let target = (self.max_bytes * 3 / 4).saturating_sub(incoming);
        let mut candidates: Vec<(Instant, String, usize)> = self
            .entries
            .iter()
            .filter(|(key, (value, _))| !keep(key, value))
            .map(|(key, (value, at))| (*at, key.clone(), entry_bytes(key, value)))
            .collect();
        candidates.sort_by_key(|(at, _, _)| *at);
        for (_, old_key, old_size) in candidates {
            if self.bytes <= target {
                break;
            }
            if self.entries.remove(&old_key).is_some() {
                self.bytes = self.bytes.saturating_sub(old_size);
            }
        }
        self.shrink_if_sparse();
    }

    fn shrink_if_sparse(&mut self) {
        if self.entries.capacity() > 64 && self.entries.len() * 4 < self.entries.capacity() {
            self.entries.shrink_to_fit();
        }
    }
}

fn entry_bytes<V: Metered>(key: &str, value: &V) -> usize {
    std::mem::size_of::<(String, (V, Instant))>() + key.len() + value.heap_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aged_map_respects_byte_budget_and_trims_oldest_to_three_quarters() {
        let max_bytes = 4 * 1024;
        let mut map = AgedMap::<String>::new(max_bytes, None);
        let start = Instant::now();
        let mut trimmed_once = false;
        for i in 0..400u64 {
            let key = format!("https://soundcloud.com/artist-{i:04}/track-{i:04}");
            let val = format!("soundcloud:tracks:{i}");
            let before = map.bytes;
            map.insert(key, val, start + Duration::from_millis(i));
            assert!(map.bytes <= max_bytes);
            if map.bytes < before {
                assert!(map.bytes <= max_bytes * 3 / 4);
                trimmed_once = true;
            }
        }
        assert!(trimmed_once);
        assert!(map.len() < 400);
        assert!(!map.contains_key("https://soundcloud.com/artist-0000/track-0000"));
        let recomputed: usize = map
            .entries
            .iter()
            .map(|(k, (v, _))| entry_bytes(k, v))
            .sum();
        assert_eq!(map.bytes, recomputed);
    }

    #[test]
    fn aged_map_drops_expired_on_sweep_and_shrinks_sparse() {
        let ttl = Duration::from_secs(60);
        let mut map = AgedMap::<String>::new(64 * 1024, Some(ttl));
        let t0 = Instant::now();
        for i in 0..200u64 {
            map.insert(format!("old-{i}"), format!("v-{i}"), t0);
        }
        let cap_before = map.entries.capacity();
        map.insert(
            "fresh".into(),
            "ok".into(),
            t0 + ttl - Duration::from_secs(5),
        );
        assert!(
            map.get_fresh_touch("old-0", t0 + ttl + Duration::from_secs(1))
                .is_none()
        );
        map.sweep(t0 + ttl + Duration::from_secs(1));
        assert_eq!(map.len(), 1);
        assert!(map.contains_key("fresh"));
        assert!(map.entries.capacity() < cap_before);
    }

    #[test]
    fn aged_map_skips_protected_keys_during_trim_and_sweep() {
        let ttl = Duration::from_secs(60);
        let mut map = AgedMap::<()>::new(2048, Some(ttl));
        let t0 = Instant::now();
        map.insert_keeping("pinned".into(), (), t0, |k, _| k == "pinned");
        for i in 1..200u64 {
            map.insert_keeping(
                format!("item-{i:04}"),
                (),
                t0 + Duration::from_millis(i),
                |k, _| k == "pinned",
            );
        }
        assert!(map.contains_key("pinned"));
        assert!(!map.contains_key("item-0001"));
        map.sweep_keeping(t0 + ttl + Duration::from_secs(10), |k, _| k == "pinned");
        assert!(map.contains_key("pinned"));
        assert_eq!(map.len(), 1);
    }
}
