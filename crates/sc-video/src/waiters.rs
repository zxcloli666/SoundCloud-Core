use std::time::Duration;

use tokio::time::Instant;

use crate::ranges::Ranges;

pub(crate) const NEAR: u64 = 1024 * 1024;
pub(crate) const RUN_MIN: u64 = 512 * 1024;
pub(crate) const STARVED: Duration = Duration::from_secs(2);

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

pub struct Gap {
    pub start: u64,
    pub end: Option<u64>,
    pub reader: u64,
}

#[derive(Default)]
pub(crate) struct ReelState {
    pub total: Option<u64>,
    pub have: Ranges,
    pub waiting: Vec<Waiter>,
    pub served: u64,
    pub readers: usize,
    pub complete: bool,
    pub committing: bool,
    pub end: Option<Result<(), String>>,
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

    pub(crate) fn unserved(&self) -> impl Iterator<Item = Waiter> {
        self.waiting
            .iter()
            .filter(|waiter| self.have.run_end(waiter.at).is_none())
            .copied()
    }
}
