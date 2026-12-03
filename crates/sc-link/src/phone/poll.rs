use std::sync::{Arc, Weak};

use super::flow::{Inner, Live, Phone, TTL_MS, minutes_left};
use super::view::PhonePhase;
use super::wire;

const POLL_MS: u64 = 2_000;
const FAST_POLL_MS: u64 = 700;

impl Phone {
    pub(super) fn poll(&self, attempt: u64) {
        let epoch = {
            let mut state = self.state();
            state.polling += 1;
            state.polling
        };
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.ctx.clock.clone();
        self.0.ctx.runtime.spawn(async move {
            poll_loop(weak, clock, attempt, epoch).await;
        });
    }

    fn polled(&self, attempt: u64, epoch: u64) -> Option<Live> {
        let state = self.state();
        (state.attempt == attempt && state.polling == epoch)
            .then(|| state.live.clone())
            .flatten()
    }

    fn polled_now(&self, attempt: u64, epoch: u64) -> bool {
        self.polled(attempt, epoch).is_some()
    }
}

async fn poll_loop(
    weak: Weak<Inner>,
    clock: Arc<dyn crate::clock::Clock>,
    attempt: u64,
    epoch: u64,
) {
    loop {
        let delay = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let phone = Phone(inner);
            match phone.state().view.phase {
                PhonePhase::Received => FAST_POLL_MS,
                _ => POLL_MS,
            }
        };
        clock.sleep(delay).await;
        let (api, link) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let phone = Phone(inner);
            let Some(link) = phone.polled(attempt, epoch) else {
                return;
            };
            let now = clock.now_ms();
            if now.saturating_sub(link.started_at) > TTL_MS {
                phone.move_to(PhonePhase::Expired);
                return;
            }
            phone.edit(attempt, |view| {
                view.minutes = minutes_left(link.started_at, now)
            });
            (phone.0.api.clone(), link)
        };
        let remote = wire::status(&api, &link.id).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let phone = Phone(inner);
        if !phone.polled_now(attempt, epoch) {
            return;
        }
        if let Ok(remote) = remote {
            let current = phone.state().view.phase;
            let next = remote.phase_after(current);
            if next != current {
                phone.move_to(next);
            }
        }
        if !phone.polled_now(attempt, epoch) || phone.state().view.phase.is_final() {
            return;
        }
    }
}
