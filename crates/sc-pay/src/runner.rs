use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sc_pay_card::{Bundle, Card, Env, Fetch, Flow, Keys, Outcome, Reject, SerialStore, Session};
use serde_json::Value;
use tokio::sync::Notify;

use crate::clock::Clock;
use crate::window::{PageVisit, PayPageJudge, PayWindow, PayWindowEnd};

const KEPT_SERIAL_FILES: [(&str, &str); 2] = [
    ("bind", "boosty_bundle_serial.txt"),
    ("token", "boosty_bundle_serial_token.txt"),
];
pub const PAGE_BUDGET_MS: u64 = 8 * 60 * 1_000;

struct CloseOnDrop<'a> {
    window: &'a Arc<dyn PayWindow>,
    epoch: &'a AtomicU64,
    mine: u64,
    armed: bool,
}

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        if self.armed && self.epoch.load(Ordering::SeqCst) == self.mine {
            self.window.close();
        }
    }
}

struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub(crate) struct CardRunner {
    keys: Keys,
    data_dir: PathBuf,
    fetch: Option<Arc<dyn Fetch>>,
    window: Option<Arc<dyn PayWindow>>,
    clock: Arc<dyn Clock>,
    session: Mutex<Option<Session>>,
    abort: Notify,
    busy: AtomicBool,
    epoch: AtomicU64,
}

impl CardRunner {
    pub(crate) fn new(
        keys_csv: &str,
        data_dir: PathBuf,
        fetch: Option<Arc<dyn Fetch>>,
        window: Option<Arc<dyn PayWindow>>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            keys: Keys::parse(keys_csv),
            data_dir,
            fetch,
            window,
            clock,
            session: Mutex::new(None),
            abort: Notify::new(),
            busy: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        }
    }

    pub(crate) fn supported(&self) -> bool {
        !self.keys.is_empty() && self.fetch.is_some() && self.window.is_some()
    }

    pub(crate) fn script_supported(&self) -> bool {
        !self.keys.is_empty() && self.fetch.is_some()
    }

    pub(crate) async fn open(
        &self,
        bundle: Bundle,
        params: Value,
        env: Env,
    ) -> Result<Flow, &'static str> {
        let fetch = self.fetch.clone().ok_or("unsupported")?;
        let needs_window = bundle.flow != Flow::Order;
        if self.keys.is_empty() || (needs_window && self.window.is_none()) {
            return Err("unsupported");
        }
        if !sc_pay_card::valid_entry(&bundle.entry) {
            return Err("entry");
        }
        let (serial, entry) = (bundle.serial, bundle.entry.clone());
        let serials = serial_store(&self.data_dir, &entry);
        let now = self.clock.now_secs();
        let keys = self.keys.clone();
        let data_dir = self.data_dir.clone();
        let opened = tokio::task::spawn_blocking(move || {
            if !data_dir.is_dir() {
                return None;
            }
            Some(sc_pay_card::open(
                bundle, params, env, &keys, &serials, now, fetch,
            ))
        })
        .await
        .map_err(|_| "worker")?
        .ok_or("worker")?;
        match opened {
            Ok(session) => {
                let flow = session.flow();
                *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(session);
                tracing::info!(entry = %entry, serial, "[PayCard] bundle accepted");
                Ok(flow)
            }
            Err(rejected) => {
                *self.session.lock().unwrap_or_else(PoisonError::into_inner) = None;
                tracing::warn!(entry = %entry, serial, code = rejected.code(), "[PayCard] bundle refused");
                Err(reject_code(&rejected))
            }
        }
    }

    pub(crate) async fn call(&self, action: &'static str) -> Result<Outcome, &'static str> {
        let session = self.current()?;
        let aborted = self.abort.notified();
        let outcome = tokio::select! {
            ran = session.call(action) => ran.unwrap_or_else(|error| Outcome::failed(error.code())),
            _ = aborted => Outcome::failed("aborted"),
        };
        tracing::info!(action, summary = %outcome_summary(&outcome), "[PayCard] order action ended");
        Ok(outcome)
    }

    pub(crate) async fn submit(
        &self,
        mut card: Card,
        tz_offset: i32,
    ) -> Result<Outcome, &'static str> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err("busy");
        }
        let _guard = BusyGuard(&self.busy);
        let session = self.current()?;
        let (year, month) = self.clock.now_ym(tz_offset);
        if let Err(invalid) = card.tidy(year, month) {
            return Ok(Outcome::Invalid {
                field: invalid.field().into(),
            });
        }
        let aborted = self.abort.notified();
        let outcome = tokio::select! {
            ran = session.submit(card) => ran.unwrap_or_else(|error| Outcome::failed(error.code())),
            _ = aborted => Outcome::failed("aborted"),
        };
        tracing::info!(summary = %outcome_summary(&outcome), "[PayCard] submit ended");
        Ok(outcome)
    }

    pub(crate) async fn page(&self, url: &str) -> Result<PageVisit, &'static str> {
        let session = self.current()?;
        if !session.takes_page(url) {
            tracing::warn!("[PayCard] page refused");
            return Ok(PageVisit::Refused);
        }
        let window = self.window.clone().ok_or("unsupported")?;
        let judge = PayPageJudge::new(session);
        let aborted = self.abort.notified();
        let mine = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let mut guard = CloseOnDrop {
            window: &window,
            epoch: &self.epoch,
            mine,
            armed: true,
        };
        let opened = window.open(url.to_string(), judge.clone());
        let budget = self.clock.sleep(PAGE_BUDGET_MS);
        tokio::select! {
            end = opened => {
                guard.armed = false;
                Ok(match end {
                    PayWindowEnd::Done | PayWindowEnd::Closed => match judge.take_outcome() {
                        Some(outcome) => PageVisit::Result(outcome),
                        None => PageVisit::Closed,
                    },
                    PayWindowEnd::Failed => PageVisit::Failed,
                })
            }
            _ = budget => Ok(PageVisit::Closed),
            _ = aborted => Ok(PageVisit::Aborted),
        }
    }

    pub(crate) fn abort(&self) {
        self.abort.notify_waiters();
        if let Some(window) = &self.window {
            window.close();
        }
    }

    pub(crate) fn close(&self) {
        self.abort();
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    fn current(&self) -> Result<Session, &'static str> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or("no_session")
    }
}

fn serial_store(data_dir: &Path, entry: &str) -> SerialStore {
    SerialStore::at(data_dir.join(serial_file(entry)))
}

pub(crate) fn serial_file(entry: &str) -> String {
    KEPT_SERIAL_FILES
        .iter()
        .find(|(kept, _)| *kept == entry)
        .map_or_else(
            || format!("pay_bundle_serial_{entry}.txt"),
            |(_, file)| (*file).to_string(),
        )
}

fn reject_code(rejected: &Reject) -> &'static str {
    rejected.code()
}

fn outcome_summary(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Failed { .. } => "failed",
        Outcome::Invalid { .. } => "invalid",
        Outcome::Page { .. } => "page",
        Outcome::Qr { .. } => "qr",
        Outcome::Open { .. } => "open",
        Outcome::Token { .. } => "token",
        Outcome::Succeeded { .. } => "succeeded",
        Outcome::Pending { .. } => "pending",
    }
}

#[cfg(test)]
mod tests {
    use super::serial_file;

    #[test]
    fn current_entries_keep_their_serial_files() {
        assert_eq!(serial_file("bind"), "boosty_bundle_serial.txt");
        assert_eq!(serial_file("token"), "boosty_bundle_serial_token.txt");
        assert_eq!(serial_file("confirm"), "pay_bundle_serial_confirm.txt");
    }
}
