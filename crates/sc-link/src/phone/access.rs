use std::sync::{Arc, Mutex, Weak};

use sc_api::Api;
use sc_app::Slice;
use serde::Serialize;
use ts_rs::TS;

use super::wire::{self, Access};
use crate::clock::Clock;
use crate::ctx::{locked, publish};

const STALE_MS: u64 = 60_000;
const GO_PLUS: &str = "high_tier";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UqAccess {
    #[default]
    Unavailable,
    NotLinked,
    RelinkNeeded,
    NoGoPlus,
    Allowed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct MobileView {
    pub loaded: bool,
    pub available: bool,
    pub linked: bool,
    pub relink_required: bool,
    pub plan: Option<String>,
    pub plan_seen_at: Option<String>,
    pub uq_opt_in: bool,
    pub uq: UqAccess,
    pub busy: bool,
}

#[derive(Clone)]
pub struct Mobile(Arc<Inner>);

pub(crate) struct MobileWeak(Weak<Inner>);

impl MobileWeak {
    pub(crate) fn upgrade(&self) -> Option<Mobile> {
        self.0.upgrade().map(Mobile)
    }
}

struct Inner {
    api: Api,
    clock: Arc<dyn Clock>,
    runtime: tokio::runtime::Handle,
    slice: Slice<MobileView>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    view: MobileView,
    fetched_at: Option<u64>,
    generation: u64,
}

impl Mobile {
    pub(crate) fn new(
        api: Api,
        clock: Arc<dyn Clock>,
        runtime: tokio::runtime::Handle,
        slice: Slice<MobileView>,
    ) -> Self {
        Self(Arc::new(Inner {
            api,
            clock,
            runtime,
            slice,
            state: Mutex::default(),
        }))
    }

    pub(crate) fn downgrade(&self) -> MobileWeak {
        MobileWeak(Arc::downgrade(&self.0))
    }

    pub fn view(&self) -> MobileView {
        self.0.slice.get()
    }

    pub async fn refresh(&self, force: bool) {
        let now = self.0.clock.now_ms();
        let generation = {
            let state = locked(&self.0.state);
            let fresh = state
                .fetched_at
                .is_some_and(|at| now.saturating_sub(at) < STALE_MS);
            if fresh && !force {
                return;
            }
            state.generation
        };
        match wire::overview(&self.0.api).await {
            Ok(access) => self.apply(generation, access.unwrap_or_default(), now),
            Err(error) => tracing::info!(%error, "the mobile access was not read"),
        }
    }

    pub(crate) fn refresh_later(&self, force: bool) {
        let this = self.clone();
        self.0
            .runtime
            .spawn(async move { this.refresh(force).await });
    }

    pub async fn unlink(&self) {
        self.busy(true);
        if let Err(error) = wire::unlink(&self.0.api).await {
            tracing::info!(%error, "the mobile profile was not unlinked");
        }
        self.refresh(true).await;
        self.busy(false);
    }

    pub async fn set_uq(&self, opt_in: bool) {
        let (generation, before) = {
            let mut state = locked(&self.0.state);
            let before = state.view.uq_opt_in;
            state.view.uq_opt_in = opt_in;
            state.view.busy = true;
            publish(&self.0.slice, &state.view);
            (state.generation, before)
        };
        match wire::choose_uq(&self.0.api, opt_in).await {
            Ok(access) => self.apply(generation, access, self.0.clock.now_ms()),
            Err(error) => {
                tracing::info!(%error, "the UQ choice was not saved");
                self.restore_uq(generation, before);
                self.refresh(true).await;
            }
        }
        self.busy(false);
    }

    fn restore_uq(&self, generation: u64, opt_in: bool) {
        let mut state = locked(&self.0.state);
        if state.generation == generation {
            state.view.uq_opt_in = opt_in;
            publish(&self.0.slice, &state.view);
        }
    }

    pub fn reset(&self) {
        let mut state = locked(&self.0.state);
        state.generation += 1;
        state.fetched_at = None;
        state.view = MobileView::default();
        publish(&self.0.slice, &state.view);
    }

    fn busy(&self, busy: bool) {
        let mut state = locked(&self.0.state);
        state.view.busy = busy;
        publish(&self.0.slice, &state.view);
    }

    fn apply(&self, generation: u64, access: Access, now: u64) {
        let mut state = locked(&self.0.state);
        if state.generation != generation {
            return;
        }
        state.fetched_at = Some(now);
        state.view = MobileView {
            loaded: true,
            busy: state.view.busy,
            ..view_of(access)
        };
        publish(&self.0.slice, &state.view);
    }
}

fn view_of(access: Access) -> MobileView {
    let relink_required = access.status.as_deref() == Some("relink_required");
    let uq = if !access.available {
        UqAccess::Unavailable
    } else if !access.linked {
        UqAccess::NotLinked
    } else if access.status.as_deref() != Some("active") {
        UqAccess::RelinkNeeded
    } else if access.plan.as_deref() == Some(GO_PLUS) {
        UqAccess::Allowed
    } else {
        UqAccess::NoGoPlus
    };
    MobileView {
        loaded: true,
        available: access.available,
        linked: access.linked,
        relink_required,
        plan: access.plan,
        plan_seen_at: access.plan_seen_at,
        uq_opt_in: access.uq_opt_in,
        uq,
        busy: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(linked: bool, status: Option<&str>, plan: Option<&str>) -> Access {
        Access {
            available: true,
            linked,
            status: status.map(str::to_owned),
            plan: plan.map(str::to_owned),
            ..Access::default()
        }
    }

    #[test]
    fn uq_follows_the_old_ladder() {
        let uq = |access: Access| view_of(access).uq;
        assert_eq!(uq(Access::default()), UqAccess::Unavailable);
        assert_eq!(uq(access(false, None, None)), UqAccess::NotLinked);
        assert_eq!(
            uq(access(true, Some("relink_required"), Some("high_tier"))),
            UqAccess::RelinkNeeded
        );
        assert_eq!(
            uq(access(true, Some("active"), Some("mid"))),
            UqAccess::NoGoPlus
        );
        assert_eq!(
            uq(access(true, Some("active"), Some("high_tier"))),
            UqAccess::Allowed
        );
        assert!(view_of(access(true, Some("relink_required"), None)).relink_required);
    }
}
