use std::time::Duration;

use tokio::time::Instant;

use crate::aged::AgedMap;

pub(crate) const MAX_RESOLVED_BYTES: usize = 256 * 1024;
pub(crate) const RESOLVED_TTL: Duration = Duration::from_secs(30 * 60);

pub(crate) struct ResolvedCache {
    entries: AgedMap<String>,
}

impl Default for ResolvedCache {
    fn default() -> Self {
        Self {
            entries: AgedMap::new(MAX_RESOLVED_BYTES, Some(RESOLVED_TTL)),
        }
    }
}

impl ResolvedCache {
    pub(crate) fn get(&mut self, url: &str) -> Option<String> {
        self.entries.get_fresh_touch(url, Instant::now()).cloned()
    }

    pub(crate) fn insert(&mut self, url: String, urn: String) {
        self.insert_at(url, urn, Instant::now());
    }

    pub(crate) fn insert_at(&mut self, url: String, urn: String, now: Instant) {
        self.entries.insert(url, urn, now);
    }

    pub(crate) fn sweep(&mut self, now: Instant) {
        self.entries.sweep(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_cache_drops_expired_on_sweep() {
        let mut cache = ResolvedCache::default();
        let t0 = Instant::now();
        cache.insert_at(
            "https://soundcloud.com/a/old".into(),
            "soundcloud:tracks:1".into(),
            t0,
        );
        cache.insert_at(
            "https://soundcloud.com/a/new".into(),
            "soundcloud:tracks:2".into(),
            t0 + RESOLVED_TTL - Duration::from_secs(10),
        );
        cache.sweep(t0 + RESOLVED_TTL + Duration::from_secs(1));
        assert!(!cache.entries.contains_key("https://soundcloud.com/a/old"));
        assert!(cache.entries.contains_key("https://soundcloud.com/a/new"));
    }
}
