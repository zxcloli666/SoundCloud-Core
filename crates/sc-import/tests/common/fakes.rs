use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sc_import::Clock;
use sc_notify::{Alert, ClickHandler, Notifier};

#[derive(Clone)]
pub struct HeldClock(Arc<AtomicU64>);

impl HeldClock {
    pub fn new(start_ms: u64) -> Self {
        Self(Arc::new(AtomicU64::new(start_ms)))
    }

    pub fn advance(&self, delta_ms: u64) -> u64 {
        self.0.fetch_add(delta_ms, Ordering::SeqCst) + delta_ms
    }

    pub fn set(&self, at_ms: u64) {
        self.0.store(at_ms, Ordering::SeqCst);
    }
}

impl Clock for HeldClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Default)]
pub struct TestNotifier {
    alerts: Arc<Mutex<Vec<Alert>>>,
}

impl TestNotifier {
    pub fn alerts(&self) -> Vec<Alert> {
        self.alerts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for TestNotifier {
    fn show(&self, alert: Alert) {
        self.alerts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(alert);
    }

    fn on_click(&self, _: ClickHandler) {}
    fn clicked(&self, _: &str) {}
}
