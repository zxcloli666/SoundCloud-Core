use sc_app::Slice;

use crate::chooser::{ChooserEnv, derive_chooser};
use crate::shared_types::PaySharedRole;
use crate::state::{Pay, PayState};

impl Pay {
    pub(crate) fn chooser_env<'a>(&self, st: &'a PayState) -> ChooserEnv<'a> {
        let (link_for_checkout, link_trial) = match st.chooser.step {
            crate::types::PayStep::Card => (st.card_link.for_checkout, st.card_link.trial),
            crate::types::PayStep::Sbp => (st.sbp_link.for_checkout, st.sbp_link.trial),
            _ => (false, false),
        };
        ChooserEnv {
            plans: &st.plans.plans,
            shared: &st.plans.shared,
            methods: &st.plans.methods,
            promo: st.plans.promo.as_ref(),
            binds: &st.binds.methods,
            binds_loaded: st.binds.loaded,
            trial: if st.subscription.premium {
                None
            } else {
                st.subscription.trial.as_ref()
            },
            offer: st.offer.as_ref(),
            is_shared_member: st.shared.role == PaySharedRole::Member,
            premium: st.subscription.premium || self.0.auth.premium(),
            link_for_checkout,
            link_trial,
            now_secs: self.0.clock.now_secs(),
            tz_offset: self.tz(),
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
        let now_ms = self.0.clock.now_ms();
        let view = {
            let mut st = self.lock();
            st.shared.member_days_left =
                crate::format::days_until(st.shared.member_of.as_ref().map(|m| m.ends_at), now_ms);
            st.shared.clone()
        };
        set_if_changed(&self.0.slices.shared, view);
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
        let now_secs = (now_ms / 1_000) as i64;
        let tz_offset = self.tz();
        {
            let mut st = self.lock();
            let is_member = st.shared.role == PaySharedRole::Member;
            let sub = &mut st.subscription;
            sub.primary_source = crate::status::primary_source(&sub.sources, now_secs).cloned();
            let ends_at = sub
                .primary_source
                .as_ref()
                .map(|s| s.ends_at)
                .or(Some(sub.premium_until));
            sub.days_left = crate::format::days_until(ends_at, now_ms);
            sub.status = crate::status::compute_star_status(
                sub.premium,
                sub.premium_until,
                &sub.sources,
                sub.renewal.as_ref(),
                sub.trial.as_ref(),
                is_member,
                now_ms,
            );
            sub.line = sub
                .status
                .as_ref()
                .map(|status| crate::star_line::star_line(status, tz_offset));
            sub.tenure = crate::tenure::tenure_of(sub.star_since, now_secs);
        }
        set_if_changed(
            &self.0.slices.subscription,
            self.lock().subscription.clone(),
        );
        self.publish_offer();
        self.publish_winback();
        self.publish_discord();
        self.publish_profiles();
        self.remind();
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
