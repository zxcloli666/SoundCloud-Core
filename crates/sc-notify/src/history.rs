use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const ONE_PER_KEY_MS: i64 = 5_000;
pub const OPEN_WITHIN_MS: i64 = 10_000;

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0)
    }
}

pub struct History {
    clock: Arc<dyn Clock>,
    shown: HashMap<String, i64>,
    opened: HashMap<String, i64>,
    once: HashSet<String>,
    pending_open: Option<(String, i64)>,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            shown: HashMap::new(),
            opened: HashMap::new(),
            once: HashSet::new(),
            pending_open: None,
        }
    }

    pub fn shown(&mut self, key: impl Into<String>) {
        let now = self.clock.now_ms();
        let key = key.into();
        self.shown.insert(key.clone(), now);
        self.pending_open = Some((key, now));
    }

    pub fn recently_shown(&self, key: &str) -> bool {
        let now = self.clock.now_ms();
        self.shown
            .get(key)
            .is_some_and(|&at| now >= at && now - at < ONE_PER_KEY_MS)
    }

    pub fn opened(&mut self, key: impl Into<String>) {
        let now = self.clock.now_ms();
        let key = key.into();
        if self.pending_open.as_ref().is_some_and(|(k, _)| k == &key) {
            self.pending_open = None;
        }
        self.opened.insert(key, now);
    }

    pub fn recently_opened(&self, key: &str) -> bool {
        let now = self.clock.now_ms();
        self.opened
            .get(key)
            .is_some_and(|&at| now >= at && now - at < OPEN_WITHIN_MS)
    }

    pub fn is_throttled(&self, key: &str) -> bool {
        self.recently_shown(key) || self.recently_opened(key)
    }

    pub fn first_alert(&mut self, key: impl Into<String>) -> bool {
        self.once.insert(key.into())
    }

    pub fn forget_open(&mut self) {
        self.pending_open = None;
    }

    pub fn take_open(&mut self) -> Option<String> {
        let (key, at) = self.pending_open.take()?;
        let now = self.clock.now_ms();
        (now >= at && now - at <= OPEN_WITHIN_MS).then_some(key)
    }

    pub fn clear(&mut self) {
        self.shown.clear();
        self.opened.clear();
        self.once.clear();
        self.pending_open = None;
    }
}
