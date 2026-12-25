use std::sync::{Arc, Weak};

use tokio::sync::watch;

use crate::clock::Clock;
use crate::state::{Inner, Pay, stop};

pub const POLL_MS: u64 = 30 * 60_000;
pub const HEARTBEAT_MS: u64 = 60_000;
pub const OFFER_STALE_MS: u64 = 5 * 60_000;
pub const SUBSCRIPTION_STALE_MS: u64 = 60_000;

impl Pay {
    pub(crate) fn start_driver(&self) {
        let account = self.account();
        let task = self.0.runtime.spawn(drive(
            Arc::downgrade(&self.0),
            self.0.clock.clone(),
            account,
            self.0.drawing.clone(),
        ));
        let mut st = self.lock();
        stop(&mut st.driver);
        st.driver = Some(task.abort_handle());
    }

    pub async fn refresh_core(&self) {
        tokio::join!(
            self.refresh_subscription(),
            self.refresh_offer(),
            self.refresh_partner()
        );
    }

    pub(crate) async fn refresh_core_weak(weak: Weak<Inner>) {
        tokio::join!(
            Pay::refresh_subscription_weak(weak.clone()),
            Pay::refresh_offer_weak(weak.clone()),
            Pay::sync_partner_weak(weak)
        );
    }

    pub(crate) fn on_focus(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let now = self.0.clock.now_ms();
        let (offer_stale, sub_stale) = {
            let st = self.lock();
            let stale =
                |at: Option<u64>, limit: u64| at.is_none_or(|at| now.saturating_sub(at) >= limit);
            (
                stale(st.moments.offer_at_ms, OFFER_STALE_MS) && !st.moments.offer_inflight,
                stale(st.sub_at_ms, SUBSCRIPTION_STALE_MS) && !st.subscription.loading,
            )
        };
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            tokio::join!(
                async {
                    if sub_stale {
                        Pay::refresh_subscription_weak(weak.clone()).await;
                    }
                },
                async {
                    if offer_stale {
                        Pay::refresh_offer_weak(weak.clone()).await;
                    }
                }
            );
        });
    }

    fn next_wait(&self, poll_at: u64, visible: bool) -> u64 {
        let now = self.0.clock.now_ms();
        let until_poll = poll_at.saturating_sub(now);
        if !visible {
            return until_poll.max(1);
        }
        let mut wait = HEARTBEAT_MS
            .min(until_poll)
            .min(until_local_midnight_ms(now, self.tz()));
        let ends = self.effective_offer().and_then(|offer| offer.ends_at);
        if let Some(ends_ms) = ends.map(|ends| (ends.max(0) as u64).saturating_mul(1_000))
            && ends_ms > now
        {
            wait = wait.min(ends_ms - now);
        }
        wait.max(1)
    }

    fn expiry_ready(&self) -> bool {
        let mut st = self.lock();
        let now = self.0.clock.now_secs();
        let expired = st
            .moments
            .offer
            .as_ref()
            .filter(|offer| offer.expired(now))
            .map(|offer| format!("{}:{:?}", offer.id, offer.ends_at));
        let fresh = expired.is_some() && expired != st.moments.expiry_checked;
        if fresh {
            st.moments.expiry_checked = expired;
        }
        fresh
    }
}

fn upgrade(weak: &Weak<Inner>) -> Option<Pay> {
    weak.upgrade().map(|inner| Pay(inner, None))
}

fn until_local_midnight_ms(now_ms: u64, tz_offset: i32) -> u64 {
    const DAY_MS: i128 = 86_400_000;
    let local = i128::from(now_ms) - i128::from(tz_offset) * 60_000;
    let rem = local.rem_euclid(DAY_MS);
    (DAY_MS - rem) as u64
}

async fn drive(
    weak: Weak<Inner>,
    clock: Arc<dyn Clock>,
    account: u64,
    mut drawing: watch::Receiver<bool>,
) {
    Pay::refresh_core_weak(weak.clone()).await;
    let mut poll_at = clock.now_ms() + POLL_MS;
    let mut slept = 0;
    loop {
        let visible = *drawing.borrow_and_update();
        let Some(pay) = upgrade(&weak) else {
            return;
        };
        let wait = pay.next_wait(poll_at, visible);
        drop(pay);
        let woke_drawing = tokio::select! {
            () = clock.sleep(wait) => {
                slept += wait;
                false
            }
            changed = drawing.changed() => {
                if changed.is_err() {
                    return;
                }
                true
            }
        };
        let shown = *drawing.borrow_and_update();
        if woke_drawing {
            if shown {
                let expired = {
                    let Some(pay) = upgrade(&weak) else {
                        return;
                    };
                    if pay.account() != account {
                        return;
                    }
                    pay.publish_subscription();
                    pay.publish_shared();
                    pay.expiry_ready()
                };
                if expired {
                    Pay::refresh_offer_weak(weak.clone()).await;
                }
            }
            continue;
        }
        let should_refresh = {
            let Some(pay) = upgrade(&weak) else {
                return;
            };
            if pay.account() != account {
                return;
            }
            let now = clock.now_ms();
            if now >= poll_at || slept >= POLL_MS {
                poll_at = now + POLL_MS;
                slept = 0;
                true
            } else {
                false
            }
        };
        if should_refresh {
            Pay::refresh_core_weak(weak.clone()).await;
        }
        if !shown {
            continue;
        }
        let expired = {
            let Some(pay) = upgrade(&weak) else {
                return;
            };
            pay.publish_subscription();
            pay.publish_shared();
            pay.expiry_ready()
        };
        if expired {
            Pay::refresh_offer_weak(weak.clone()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::until_local_midnight_ms;

    #[test]
    fn local_midnight_wait_follows_timezone_offset() {
        let utc_midnight = 1_800_057_600_000u64;
        assert_eq!(until_local_midnight_ms(utc_midnight - 30_000, 0), 30_000);
        assert_eq!(until_local_midnight_ms(utc_midnight, 0), 86_400_000);
        let msk_before = utc_midnight - 3 * 3_600_000 - 45_000;
        assert_eq!(until_local_midnight_ms(msk_before, -180), 45_000);
        let est_before = utc_midnight + 5 * 3_600_000 - 15_000;
        assert_eq!(until_local_midnight_ms(est_before, 300), 15_000);
    }
}
