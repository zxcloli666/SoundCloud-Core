use std::sync::Weak;

use crate::error::{ClientError, order_failure_of_client};
use crate::methods::ordered_methods;
use crate::state::{Inner, Pay};
use crate::status::normalize_trial;
use crate::wire::{BindsPayload, PlansPayload, SubscriptionPayload};

impl Pay {
    pub(crate) async fn refresh_plans_weak(weak: Weak<Inner>) {
        let client = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            {
                let mut st = pay.lock();
                st.plans.loading = true;
                st.plans.error = None;
            }
            pay.publish_plans();
            pay.0.client.clone()
        };
        let result = client.plans().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Pay(inner, None).apply_plans(result);
    }

    pub async fn refresh_plans(&self) {
        {
            let mut st = self.lock();
            st.plans.loading = true;
            st.plans.error = None;
        }
        self.publish_plans();
        let result = self.0.client.plans().await;
        self.apply_plans(result);
    }

    fn apply_plans(&self, result: Result<PlansPayload, ClientError>) {
        match result {
            Ok(data) => {
                {
                    let mut st = self.lock();
                    st.plans.loading = false;
                    st.plans_failed_at_ms = None;
                    st.plans.loaded = true;
                    st.plans.error = None;
                    st.plans.plans = data.plans;
                    st.plans.shared = data.shared;
                    st.plans.methods = ordered_methods(&data.methods);
                    st.plans.promo = data.promo;
                }
                self.publish_plans();
                self.publish_chooser();
                self.publish_moment();
                self.publish_winback();
            }
            Err(error) => {
                {
                    let mut st = self.lock();
                    st.plans.loading = false;
                    st.plans_failed_at_ms = Some(self.0.clock.now_ms());
                    st.plans.error = Some(order_failure_of_client(&error));
                }
                self.publish_plans();
            }
        }
    }

    pub(crate) async fn refresh_subscription_weak(weak: Weak<Inner>) {
        let (account, seq, client) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if !pay.0.auth.logged_in() {
                return;
            }
            let account = pay.account();
            let seq = {
                let mut st = pay.lock();
                st.subscription.loading = true;
                st.subscription.error = None;
                st.sub_seq += 1;
                st.sub_seq
            };
            pay.publish_subscription();
            (account, seq, pay.0.client.clone())
        };
        let result = client.subscription().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Pay(inner, None).apply_subscription(account, seq, result);
    }

    pub async fn refresh_subscription(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        let seq = {
            let mut st = self.lock();
            st.subscription.loading = true;
            st.subscription.error = None;
            st.sub_seq += 1;
            st.sub_seq
        };
        self.publish_subscription();
        let result = self.0.client.subscription().await;
        self.apply_subscription(account, seq, result);
    }

    fn apply_subscription(
        &self,
        account: u64,
        seq: u64,
        result: Result<SubscriptionPayload, ClientError>,
    ) {
        match result {
            Ok(data) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    if st.sub_seq != seq {
                        return;
                    }
                    st.subscription.loading = false;
                    st.subscription.loaded = true;
                    st.subscription.error = None;
                    st.subscription.premium = data.premium;
                    st.subscription.premium_until = data.premium_until;
                    st.subscription.star_since = data.star_since;
                    st.subscription.last_ended_at = data.last_ended_at;
                    st.subscription.sources = data.sources;
                    st.subscription.renewal = data.renewal;
                    st.subscription.paused_renewal = data.paused_renewal;
                    st.subscription.trial = Some(normalize_trial(data.trial));
                    st.subscription.discord = data.discord;
                    st.sub_at_ms = Some(self.0.clock.now_ms());
                }
                self.publish_subscription();
                self.publish_chooser();
                if data.premium != self.0.auth.premium() {
                    self.0.auth.trigger_premium_check();
                }
            }
            Err(error) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    if st.sub_seq != seq {
                        return;
                    }
                    st.subscription.loading = false;
                    st.subscription.error = Some(order_failure_of_client(&error));
                }
                self.publish_subscription();
            }
        }
    }

    pub(crate) async fn refresh_binds_weak(weak: Weak<Inner>) {
        let (account, client) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if !pay.0.auth.logged_in() {
                return;
            }
            let account = pay.account();
            pay.lock().binds.loading = true;
            pay.publish_binds();
            (account, pay.0.client.clone())
        };
        let result = client.binds().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Pay(inner, None).apply_binds(account, result);
    }

    pub async fn refresh_binds(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        self.lock().binds.loading = true;
        self.publish_binds();
        let result = self.0.client.binds().await;
        self.apply_binds(account, result);
    }

    fn apply_binds(&self, account: u64, result: Result<BindsPayload, ClientError>) {
        match result {
            Ok(data) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.binds.loading = false;
                    st.binds.loaded = true;
                    st.binds.methods = data.methods;
                    if let Some(trial) = data.trial {
                        st.subscription.trial = Some(normalize_trial(trial));
                    }
                }
                self.publish_binds();
                self.publish_subscription();
                self.publish_chooser();
            }
            Err(_) => {
                let Some(mut st) = self.lock_for(account) else {
                    return;
                };
                st.binds.loading = false;
                st.binds.loaded = true;
                drop(st);
                self.publish_binds();
                self.publish_chooser();
            }
        }
    }
}
