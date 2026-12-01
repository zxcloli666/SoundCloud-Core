use super::flow::{Live, Phone, TTL_MS, minutes_left};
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
        let this = self.clone();
        self.0.ctx.runtime.spawn(async move {
            this.poll_loop(attempt, epoch).await;
        });
    }

    async fn poll_loop(&self, attempt: u64, epoch: u64) {
        let ctx = &self.0.ctx;
        loop {
            let delay = match self.state().view.phase {
                PhonePhase::Received => FAST_POLL_MS,
                _ => POLL_MS,
            };
            ctx.clock.sleep(delay).await;
            let Some(link) = self.polled(attempt, epoch) else {
                return;
            };
            let now = ctx.clock.now_ms();
            if now.saturating_sub(link.started_at) > TTL_MS {
                self.move_to(PhonePhase::Expired);
                return;
            }
            self.edit(attempt, |view| {
                view.minutes = minutes_left(link.started_at, now)
            });
            if let Ok(remote) = wire::status(&self.0.api, &link.id).await {
                if !self.polled_now(attempt, epoch) {
                    return;
                }
                let current = self.state().view.phase;
                let next = remote.phase_after(current);
                if next != current {
                    self.move_to(next);
                }
            }
            if !self.polled_now(attempt, epoch) || self.state().view.phase.is_final() {
                return;
            }
        }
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
