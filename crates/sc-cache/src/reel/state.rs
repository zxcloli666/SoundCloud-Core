use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};

pub(crate) use super::waiters::Gap;
use super::waiters::{NEAR, RUN_MIN, ReelState};
use crate::cache::CacheWeak;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::progress::Tracking;
use crate::sync::lock;

pub(crate) const MIN_WINDOW: u64 = 256 * 1024;
pub(crate) const MAX_WINDOW: u64 = 2 * 1024 * 1024;

const SLOW_LINK_BPS: u64 = 64 * 1024;
const WINDOW_SECS: u64 = 5;

pub(crate) struct ReelInit {
    pub urn: String,
    pub part_path: PathBuf,
    pub target_path: PathBuf,
    pub quality: PlaybackQuality,
    pub source: DownloadSource,
    pub expected_duration_ms: Option<u64>,
    pub liked: bool,
    pub cache: CacheWeak,
    pub runtime: Handle,
}

pub(crate) struct AudioReel {
    pub(crate) urn: String,
    pub(crate) part_path: PathBuf,
    pub(crate) target_path: PathBuf,
    pub(crate) source: DownloadSource,
    pub(crate) expected_duration_ms: Option<u64>,
    pub(crate) liked: bool,
    pub(crate) cache: CacheWeak,
    pub(crate) runtime: Handle,
    pub(crate) quality: Mutex<PlaybackQuality>,
    pub(crate) state: Mutex<ReelState>,
    pub(crate) condvar: Condvar,
    pub(crate) poke: Notify,
    pub(crate) changed: watch::Sender<()>,
    pub(crate) commit_tx: watch::Sender<Option<Result<PathBuf, String>>>,
    pub(crate) range_requests: AtomicU64,
    pub(crate) speed_bps: AtomicU64,
    next_waiter: AtomicU64,
}

impl AudioReel {
    pub(crate) fn new(init: ReelInit) -> Arc<Self> {
        Arc::new(Self {
            urn: init.urn,
            part_path: init.part_path,
            target_path: init.target_path,
            source: init.source,
            expected_duration_ms: init.expected_duration_ms,
            liked: init.liked,
            cache: init.cache,
            runtime: init.runtime,
            quality: Mutex::new(init.quality),
            state: Mutex::default(),
            condvar: Condvar::new(),
            poke: Notify::new(),
            changed: watch::Sender::new(()),
            commit_tx: watch::Sender::new(None),
            range_requests: AtomicU64::new(0),
            speed_bps: AtomicU64::new(0),
            next_waiter: AtomicU64::new(0),
        })
    }

    pub(crate) fn next_waiter_id(&self) -> u64 {
        self.next_waiter.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, ReelState> {
        lock(&self.state)
    }

    pub(crate) fn quality(&self) -> PlaybackQuality {
        *lock(&self.quality)
    }

    pub(crate) fn set_quality(&self, quality: PlaybackQuality) {
        *lock(&self.quality) = quality;
    }

    pub(crate) fn attach_tracking(&self, tracking: Tracking) {
        let mut state = self.state();
        if !state.committed && state.failed.is_none() {
            state.tracking = Some(tracking);
        }
    }

    pub(crate) fn total(&self) -> Option<u64> {
        self.state().total
    }

    pub(crate) fn supports_range(&self) -> bool {
        self.state().supports_range
    }

    pub(crate) fn is_opened(&self) -> bool {
        self.state().opened
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.state().complete
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.state().failed.is_some()
    }

    pub(crate) fn is_done(&self) -> bool {
        let state = self.state();
        state.complete || state.committing || state.committed || state.failed.is_some()
    }

    pub(crate) fn bytes_downloaded(&self) -> u64 {
        self.state().have.downloaded()
    }

    pub(crate) fn have_complete(&self, total: u64) -> bool {
        self.state().have.complete(total)
    }

    pub(crate) fn inc_range_requests(&self) {
        self.range_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_speed(&self, bps: u64) {
        if bps == 0 {
            return;
        }
        let prev = self.speed_bps.load(Ordering::Relaxed);
        let next = if prev == 0 { bps } else { (prev + bps) / 2 };
        self.speed_bps.store(next, Ordering::Relaxed);
    }

    pub(crate) fn adaptive_window(&self) -> u64 {
        let bps = self.speed_bps.load(Ordering::Relaxed);
        if bps < SLOW_LINK_BPS {
            return MIN_WINDOW;
        }
        bps.saturating_mul(WINDOW_SECS)
            .clamp(MIN_WINDOW, MAX_WINDOW)
    }

    pub(crate) fn should_abort(&self) -> bool {
        self.state().should_abort()
    }

    pub(crate) fn learn(&self, total: Option<u64>, supports_range: bool) -> Result<(), String> {
        let mut state = self.state();
        if let Some(total) = total {
            let known = *state.total.get_or_insert(total);
            if known != total {
                return Err("the size changed".into());
            }
        }
        state.supports_range = supports_range;
        drop(state);
        self.changed.send_replace(());
        Ok(())
    }

    pub(crate) fn landed(&self, part: Range<u64>) {
        self.state().have.add(part);
        self.condvar.notify_all();
        self.changed.send_replace(());
    }

    pub(crate) fn mark_opened(&self) {
        {
            let mut state = self.state();
            if state.opened {
                return;
            }
            state.opened = true;
        }
        self.changed.send_replace(());
    }

    pub(crate) async fn opened(&self) -> Result<(), String> {
        let mut changed = self.changed.subscribe();
        loop {
            {
                let state = self.state();
                if state.opened {
                    return Ok(());
                }
                if let Some(err) = &state.failed {
                    return Err(err.clone());
                }
            }
            changed.changed().await.map_err(|err| err.to_string())?;
        }
    }

    pub(crate) fn asks_elsewhere(&self, gap: &Gap, at: u64) -> bool {
        let state = self.state();
        if !state.supports_range {
            return false;
        }
        let ran = at >= gap.start.saturating_add(RUN_MIN);
        state.unserved().any(|waiter| {
            let near = (at..at.saturating_add(NEAR)).contains(&waiter.at);
            !near && (waiter.reader > gap.reader || (ran && waiter.starved()))
        })
    }

    pub(crate) fn gap(&self) -> Option<Gap> {
        let mut state = self.state();
        if state.complete || state.committing || state.committed || state.failed.is_some() {
            return None;
        }
        if state.should_abort() {
            return None;
        }
        let next = state.next();
        let from = next.map_or(0, |waiter| state.lowest_near(waiter.at));
        state.served = next.map_or(0, |waiter| waiter.reader.max(state.served));
        let reader = state.served;
        let window = self.adaptive_window();
        let Some(total) = state.total else {
            return Some(Gap {
                start: 0,
                end: Some(window),
                reader,
            });
        };
        let raw = state
            .have
            .gap(from, total)
            .or_else(|| state.have.gap(0, total))?;
        let remaining = raw.end - raw.start;
        let end = if remaining <= window + window / 2 {
            raw.end
        } else {
            raw.start + window
        };
        Some(Gap {
            start: raw.start,
            end: Some(end),
            reader,
        })
    }
}
