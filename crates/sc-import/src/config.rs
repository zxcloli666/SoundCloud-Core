use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_SPOTIFY: &str = "https://open.spotify.com";
pub const DEFAULT_SPOTIFY_API: &str = "https://api.spotify.com/v1";
pub const DEFAULT_YANDEX: &str = "https://api.music.yandex.net";
pub const DEFAULT_YOUTUBE: &str = "https://www.youtube.com";
pub const DEFAULT_VK: &str = "https://api.vk.com/method";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub spotify: String,
    pub spotify_api: String,
    pub yandex: String,
    pub youtube: String,
    pub vk: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            spotify: DEFAULT_SPOTIFY.to_string(),
            spotify_api: DEFAULT_SPOTIFY_API.to_string(),
            yandex: DEFAULT_YANDEX.to_string(),
            youtube: DEFAULT_YOUTUBE.to_string(),
            vk: DEFAULT_VK.to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Timing {
    pub sync_interval: Duration,
    pub sync_tick: Duration,
    pub sync_first_tick: Duration,
    pub sync_backoff_start: Duration,
    pub sync_stagger: Duration,
    pub match_retry_pause: Duration,
    pub match_retry_max: Duration,
    pub spotify_retry_pause: Duration,
    pub ym_retry_pause: Duration,
    pub vk_retry_pause: Duration,
    pub conflict_retry_pause: Duration,
    pub session_persist_delay: Duration,
    pub pending_ttl: Duration,
    pub pending_gone_ttl: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            sync_interval: Duration::from_secs(6 * 60 * 60),
            sync_tick: Duration::from_secs(60),
            sync_first_tick: Duration::from_secs(20),
            sync_backoff_start: Duration::from_secs(15 * 60),
            sync_stagger: Duration::from_secs(17 * 60),
            match_retry_pause: Duration::from_secs(2),
            match_retry_max: Duration::from_secs(30),
            spotify_retry_pause: Duration::from_millis(600),
            ym_retry_pause: Duration::from_millis(500),
            vk_retry_pause: Duration::from_millis(500),
            conflict_retry_pause: Duration::from_secs(5),
            session_persist_delay: Duration::from_millis(400),
            pending_ttl: Duration::from_secs(24 * 60 * 60),
            pending_gone_ttl: Duration::from_secs(60 * 60),
        }
    }
}

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    }
}

pub const LEGACY_ACCOUNT: &str = "legacy";

pub trait TokenVault: Send + Sync {
    fn load(&self, account: &str) -> Result<Option<String>, String>;
    fn save(&self, account: &str, token: &str) -> Result<(), String>;
    fn clear(&self, account: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct MemoryVault {
    tokens: Mutex<HashMap<String, String>>,
}

impl MemoryVault {
    pub fn with_token(account: impl Into<String>, token: impl Into<String>) -> Self {
        let vault = Self::default();
        vault
            .tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account.into(), token.into());
        vault
    }
}

impl TokenVault for MemoryVault {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self
            .tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(account)
            .cloned())
    }

    fn save(&self, account: &str, token: &str) -> Result<(), String> {
        self.tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account.to_string(), token.to_string());
        Ok(())
    }

    fn clear(&self, account: &str) -> Result<(), String> {
        self.tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(account);
        Ok(())
    }
}
