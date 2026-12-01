use sc_app::Slice;

use crate::chooser::{ChooserEnv, derive_chooser};
use crate::shared_types::PaySharedRole;
use crate::state::{Pay, PayState};

impl Pay {
    pub(crate) fn chooser_env<'a>(&self, st: &'a PayState) -> ChooserEnv<'a> {
        ChooserEnv {
            plans: &st.plans.plans,
            shared: &st.plans.shared,
            methods: &st.plans.methods,
            binds: &st.binds.methods,
            binds_loaded: st.binds.loaded,
            trial: if st.subscription.premium {
                None
            } else {
                st.subscription.trial.as_ref()
            },
            offer: st.offer.as_ref(),
            is_shared_member: st.shared.role == PaySharedRole::Member,
            now_secs: self.0.clock.now_secs(),
            tz_offset: self.0.tz_offset,
        }
    }

    pub(crate) fn publish_plans(&self) {
        set_if_changed(&self.0.slices.plans, self.lock().plans.clone());
    }

    pub(crate) fn publish_order(&self) {
        set_if_changed(&self.0.slices.order, self.lock().order.clone());
    }

    pub(crate) fn publish_binds(&self) {
        set_if_changed(&self.0.slices.binds, self.lock().binds.clone());
    }

    pub(crate) fn publish_card_link(&self) {
        set_if_changed(&self.0.slices.card_link, self.lock().card_link.clone());
    }

    pub(crate) fn publish_sbp_link(&self) {
        set_if_changed(&self.0.slices.sbp_link, self.lock().sbp_link.clone());
    }

    pub(crate) fn publish_shared(&self) {
        set_if_changed(&self.0.slices.shared, self.lock().shared.clone());
    }

    pub(crate) fn publish_redeem(&self) {
        set_if_changed(&self.0.slices.redeem, self.lock().redeem.clone());
    }

    pub(crate) fn publish_growth(&self) {
        set_if_changed(&self.0.slices.growth, self.lock().growth.clone());
    }

    pub(crate) fn publish_chooser(&self) {
        let st = self.lock();
        let view = derive_chooser(&st.chooser, &self.chooser_env(&st));
        set_if_changed(&self.0.slices.chooser, view);
    }

    pub(crate) fn publish_subscription(&self) {
        let now_ms = self.0.clock.now_ms();
        let mut st = self.lock();
        let is_member = st.shared.role == PaySharedRole::Member;
        st.subscription.status = crate::status::compute_star_status(
            st.subscription.premium,
            st.subscription.premium_until,
            &st.subscription.sources,
            st.subscription.renewal.as_ref(),
            st.subscription.trial.as_ref(),
            is_member,
            now_ms,
        );
        set_if_changed(&self.0.slices.subscription, st.subscription.clone());
    }
}

pub(crate) fn set_if_changed<T: PartialEq + serde::Serialize + ts_rs::TS + 'static>(
    slice: &Slice<T>,
    value: T,
) {
    if slice.read(|current| *current != value) {
        slice.set(value);
    }
}
