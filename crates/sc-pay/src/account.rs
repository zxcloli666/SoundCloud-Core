use crate::state::{Pay, PayState, stop};

impl Pay {
    pub(crate) fn reset_account(&self) {
        {
            let mut st = self.lock();
            st.tasks.stop_all();
            stop(&mut st.driver);
            let plans = st.plans.clone();
            let profiles: Vec<String> = st.profiles.keys().cloned().collect();
            let artists: Vec<String> = st.artists.keys().cloned().collect();
            let mut next = PayState {
                plans,
                ..PayState::default()
            };
            next.tasks.order_gen = st.tasks.order_gen + 1;
            next.tasks.card_gen = st.tasks.card_gen + 1;
            next.tasks.sbp_gen = st.tasks.sbp_gen + 1;
            next.tasks.account_gen = st.tasks.account_gen + 1;
            *st = next;
            for id in profiles {
                self.0.slices.profiles.remove(&id);
            }
            for id in artists {
                self.0.slices.artists.remove(&id);
            }
        }
        self.0.runner.close();
        self.publish_chooser();
        self.publish_order();
        self.publish_subscription();
        self.publish_binds();
        self.publish_card_link();
        self.publish_sbp_link();
        self.publish_shared();
        self.publish_redeem();
        self.publish_growth();
        self.publish_partner();
        if self.0.auth.logged_in() {
            self.start_driver();
        }
        self.0.account_resets.send_modify(|count| *count += 1);
    }
}
