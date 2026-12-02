#![allow(dead_code)]

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use sc_app::{Opener, PortError, Window};
use sc_net::SystemProxy;
use sc_net::wreq::{Proxy, Uri};
use sc_news::Clock;
use tokio::sync::Notify;

pub struct DirectOnly;

impl SystemProxy for DirectOnly {
    fn proxy_for(&self, _uri: &Uri) -> Option<Proxy> {
        None
    }
}

pub struct TestClock {
    unix_ms: Arc<AtomicU64>,
    mono_ms: Arc<AtomicU64>,
    wake: Arc<Notify>,
}

impl TestClock {
    pub fn new(unix_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            unix_ms: Arc::new(AtomicU64::new(unix_ms)),
            mono_ms: Arc::new(AtomicU64::new(10_000)),
            wake: Arc::new(Notify::new()),
        })
    }

    pub fn advance_mono_ms(&self, delta: u64) {
        self.mono_ms.fetch_add(delta, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    pub fn advance_both_ms(&self, delta: u64) {
        self.unix_ms.fetch_add(delta, Ordering::SeqCst);
        self.mono_ms.fetch_add(delta, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

impl Clock for TestClock {
    fn now_unix_ms(&self) -> u64 {
        self.unix_ms.load(Ordering::SeqCst)
    }

    fn now_mono_ms(&self) -> u64 {
        self.mono_ms.load(Ordering::SeqCst)
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let delta = duration.as_millis().min(u64::MAX as u128) as u64;
        let target = self.mono_ms.load(Ordering::SeqCst).saturating_add(delta);
        let mono = Arc::clone(&self.mono_ms);
        let wake = Arc::clone(&self.wake);
        Box::pin(async move {
            loop {
                let notified = wake.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if mono.load(Ordering::SeqCst) >= target {
                    return;
                }
                notified.await;
            }
        })
    }
}

pub struct NoWindow;

impl Window for NoWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }

    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

pub struct RecordingOpener {
    pub opened: Mutex<Vec<String>>,
}

impl RecordingOpener {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            opened: Mutex::new(Vec::new()),
        })
    }

    pub fn urls(&self) -> Vec<String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Opener for RecordingOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_owned());
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}
