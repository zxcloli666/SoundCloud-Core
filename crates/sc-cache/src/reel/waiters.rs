use std::time::{Duration, Instant};

use super::ranges::Ranges;

pub(crate) const NEAR: u64 = 512 * 1024;
pub(crate) const RUN_MIN: u64 = 256 * 1024;
const STARVED: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(crate) struct Waiter {
    pub reader: u64,
    pub at: u64,
    pub since: Instant,
}

impl Waiter {
    pub(crate) fn starved(&self) -> bool {
        self.since.elapsed() >= STARVED
    }
}

pub(crate) struct Gap {
    pub start: u64,
    pub end: Option<u64>,
    pub reader: u64,
}

#[derive(Default)]
pub(crate) struct ReelState {
    pub total: Option<u64>,
    pub supports_range: bool,
    pub have: Ranges,
    pub waiting: Vec<Waiter>,
    pub served: u64,
    pub readers: usize,
    pub pinned_waiter: usize,
    pub opened: bool,
    pub complete: bool,
    pub committing: bool,
    pub committed: bool,
    pub remove_part_on_close: bool,
    pub failed: Option<String>,
    pub tracking: Option<crate::progress::Tracking>,
}

impl ReelState {
    pub(crate) fn next(&self) -> Option<Waiter> {
        let newest = self.unserved().max_by_key(|waiter| waiter.reader);
        let fresh = newest.filter(|waiter| waiter.reader > self.served);
        let starved = self
            .unserved()
            .filter(Waiter::starved)
            .min_by_key(|waiter| waiter.since);
        fresh.or(starved).or(newest)
    }

    pub(crate) fn lowest_near(&self, at: u64) -> u64 {
        self.unserved()
            .map(|waiter| waiter.at)
            .filter(|near| (*near..*near + NEAR).contains(&at))
            .min()
            .unwrap_or(at)
    }

    pub(crate) fn unserved(&self) -> impl Iterator<Item = Waiter> + '_ {
        self.waiting
            .iter()
            .filter(|waiter| self.have.run_end(waiter.at).is_none())
            .copied()
    }

    pub(crate) fn should_abort(&self) -> bool {
        if self.complete || self.committing || self.committed {
            return false;
        }
        if self.readers > 0 || self.pinned_waiter > 0 {
            return false;
        }
        let downloaded = self.have.downloaded();
        match self.total {
            Some(total) if total > 0 => downloaded.saturating_mul(2) < total,
            _ => true,
        }
    }
}
