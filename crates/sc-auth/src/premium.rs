use std::sync::Arc;
use std::time::Duration;

use sc_api::{Call, SUBSCRIPTION_PATH, Session};
use serde::Deserialize;
use tokio::time::{Instant, MissedTickBehavior};

use crate::auth::{Auth, AuthChange};

const COOLDOWN: Duration = Duration::from_secs(30);
const BOOT_TIMEOUT: Duration = Duration::from_secs(8);
const POLL: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Subscription {
    premium: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Boot,
    Now,
    Cooled,
}

async fn check_weak(weak: std::sync::Weak<crate::auth::Inner>, generation: u64, check: Check) {
    let api = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let auth = Auth(inner);
        let now = Instant::now();
        let mut state = auth.state();
        let cooling = check == Check::Cooled
            && state
                .premium_at
                .is_some_and(|at| now.saturating_duration_since(at) < COOLDOWN);
        if state.generation != generation || !auth.logged_in() || state.premium_busy || cooling {
            return;
        }
        state.premium_busy = true;
        state.premium_at = Some(now);
        auth.0.api.clone()
    };
    let mut call = Call::get(SUBSCRIPTION_PATH);
    if check == Check::Boot {
        call = call.timeout(BOOT_TIMEOUT);
    }
    let answer = api.call::<Subscription>(call).await;
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let auth = Auth(inner);
    {
        let mut state = auth.state();
        if state.generation != generation {
            return;
        }
        state.premium_busy = false;
    }
    match answer {
        Ok(subscription) => {
            auth.apply_premium(generation, subscription.premium);
        }
        Err(error) => tracing::info!(
            "[Premium] check failed, keeping premium={}: {error}",
            auth.premium()
        ),
    }
}

impl Auth {
    pub async fn refresh_premium(&self) -> bool {
        let generation = self.state().generation;
        self.check(generation, Check::Now).await;
        self.premium()
    }

    pub fn trigger_premium_check(&self) {
        let generation = self.state().generation;
        self.check_premium(generation, Check::Now);
    }

    pub(crate) fn suspect_premium(&self) {
        let generation = self.state().generation;
        self.check_premium(generation, Check::Cooled);
    }

    pub(crate) fn check_premium(&self, generation: u64, check: Check) {
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            check_weak(weak, generation, check).await;
        });
    }

    pub(crate) fn poll_premium(&self) {
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            let mut ticks = tokio::time::interval_at(Instant::now() + POLL, POLL);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let auth = Auth(inner);
                let (generation, validated) = {
                    let state = auth.state();
                    (state.generation, state.validated)
                };
                if validated {
                    auth.check(generation, Check::Cooled).await;
                }
            }
        });
    }

    async fn check(&self, generation: u64, check: Check) {
        let now = Instant::now();
        {
            let mut state = self.state();
            let cooling = check == Check::Cooled
                && state
                    .premium_at
                    .is_some_and(|at| now.saturating_duration_since(at) < COOLDOWN);
            if state.generation != generation || !self.logged_in() || state.premium_busy || cooling
            {
                return;
            }
            state.premium_busy = true;
            state.premium_at = Some(now);
        }
        let mut call = Call::get(SUBSCRIPTION_PATH);
        if check == Check::Boot {
            call = call.timeout(BOOT_TIMEOUT);
        }
        let answer = self.0.api.call::<Subscription>(call).await;
        {
            let mut state = self.state();
            if state.generation != generation {
                return;
            }
            state.premium_busy = false;
        }
        match answer {
            Ok(subscription) => self.set_premium(generation, subscription.premium).await,
            Err(error) => tracing::info!(
                "[Premium] check failed, keeping premium={}: {error}",
                self.premium()
            ),
        }
    }

    fn apply_premium(&self, generation: u64, premium: bool) -> bool {
        let token = {
            let state = self.state();
            if state.generation != generation {
                return false;
            }
            self.0.doc.update(|stored| {
                if stored.premium == premium || stored.token.is_none() {
                    return None;
                }
                stored.premium = premium;
                stored.token.clone()
            })
        };
        let Some(token) = token else {
            return false;
        };
        tracing::info!("[Premium] premium={premium}");
        self.0.api.set_session(Some(Session { token, premium }));
        self.send(AuthChange::Premium(premium));
        self.publish();
        true
    }

    async fn set_premium(&self, generation: u64, premium: bool) {
        if self.apply_premium(generation, premium) {
            self.flush().await;
        }
    }
}
