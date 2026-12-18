use crate::code::{PayCodeKind, parse_code};
use crate::error::{
    PayCodeError, redeem_failure_of_client, ref_failure_of_client, shared_failure_of_client,
};
use crate::link_views::{PayRedeemResult, PayRedeemView};
use crate::shared_types::PayRefBonus;
use crate::state::Pay;
use crate::types::{PaySource, PaySourceCategory, PayStep};

impl Pay {
    pub fn redeem_input(&self, raw: &str) {
        let parsed = parse_code(raw);
        {
            let mut st = self.lock();
            st.redeem.raw = if parsed.kind == PayCodeKind::Join {
                format!("JOIN{}", parsed.body)
            } else {
                parsed.body.clone()
            };
            st.redeem.kind = parsed.kind;
            st.redeem.body = parsed.body;
            st.redeem.formatted = parsed.formatted;
            st.redeem.valid = parsed.valid;
            st.redeem.error = None;
        }
        self.publish_redeem();
    }

    pub async fn redeem_submit(&self, code: Option<String>) {
        if let Some(raw) = code {
            self.redeem_input(&raw);
        }
        let account = self.account();
        let (kind, formatted, valid) = {
            let mut st = self.lock();
            if !st.redeem.valid || st.redeem.submitting {
                return;
            }
            st.redeem.submitting = true;
            st.redeem.error = None;
            (st.redeem.kind, st.redeem.formatted.clone(), st.redeem.valid)
        };
        if !valid {
            return;
        }
        self.publish_redeem();

        match kind {
            PayCodeKind::Star => match self.0.client.redeem(&formatted).await {
                Ok(done) => {
                    {
                        let Some(mut st) = self.lock_for(account) else {
                            return;
                        };
                        st.redeem = PayRedeemView {
                            last_redeemed: Some(PayRedeemResult {
                                plan_id: done.plan_id,
                                period_days: done.period_days,
                                premium_until: done.premium_until,
                            }),
                            ..PayRedeemView::default()
                        };
                        if done.premium_until > self.0.clock.now_secs() {
                            st.subscription.premium = true;
                            st.subscription.premium_until =
                                st.subscription.premium_until.max(done.premium_until);
                            if let Some(code_src) = st
                                .subscription
                                .sources
                                .iter_mut()
                                .find(|s| s.category == PaySourceCategory::Code)
                            {
                                code_src.ends_at = code_src.ends_at.max(done.premium_until);
                            } else {
                                st.subscription.sources.push(PaySource {
                                    category: PaySourceCategory::Code,
                                    ends_at: done.premium_until,
                                    renews: false,
                                });
                            }
                        }
                        st.chooser.step = PayStep::Manage;
                    }
                    self.publish_redeem();
                    self.publish_subscription();
                    self.publish_chooser();
                    self.sync_after_entitlement_change(false).await;
                }
                Err(error) => {
                    {
                        let Some(mut st) = self.lock_for(account) else {
                            return;
                        };
                        st.redeem.submitting = false;
                        st.redeem.error =
                            Some(PayCodeError::Redeem(redeem_failure_of_client(&error)));
                    }
                    self.publish_redeem();
                }
            },
            PayCodeKind::Join => match self.0.client.shared_join(&formatted).await {
                Ok(_) => {
                    {
                        let Some(mut st) = self.lock_for(account) else {
                            return;
                        };
                        st.redeem = PayRedeemView::default();
                        st.chooser.step = PayStep::Manage;
                    }
                    self.publish_redeem();
                    self.publish_chooser();
                    self.sync_after_entitlement_change(true).await;
                }
                Err(error) => {
                    {
                        let Some(mut st) = self.lock_for(account) else {
                            return;
                        };
                        st.redeem.submitting = false;
                        st.redeem.error =
                            Some(PayCodeError::Shared(shared_failure_of_client(&error)));
                    }
                    self.publish_redeem();
                }
            },
        }
    }

    pub async fn refresh_gifts(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        self.lock().growth.gifts_loading = true;
        self.publish_growth();
        let gifts = self.0.client.gifts().await;
        let Some(mut st) = self.lock_for(account) else {
            return;
        };
        st.growth.gifts_loading = false;
        if let Ok(data) = gifts {
            st.growth.gifts = data.gifts;
        }
        drop(st);
        self.publish_growth();
    }

    pub async fn refresh_referral(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        let account = self.account();
        self.lock().growth.referral_loading = true;
        self.publish_growth();
        let referral = self.0.client.referral().await;
        let Some(mut st) = self.lock_for(account) else {
            return;
        };
        st.growth.referral_loading = false;
        if let Ok(data) = referral {
            st.growth.referral = Some(data);
        }
        drop(st);
        self.publish_growth();
    }

    pub async fn check_ref(&self, code: &str) {
        let trimmed = code.trim().to_uppercase();
        if trimmed.is_empty() {
            return;
        }
        let account = self.account();
        {
            let mut st = self.lock();
            st.growth.ref_checking = true;
            st.growth.ref_error = None;
        }
        self.publish_growth();
        match self.0.client.check_ref(&trimmed).await {
            Ok(data) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.growth.ref_checking = false;
                    st.growth.ref_error = None;
                    st.chooser.ref_bonus = Some(PayRefBonus {
                        code: trimmed,
                        days: data.bonus_days,
                    });
                }
                self.publish_growth();
                self.publish_chooser();
            }
            Err(error) => {
                {
                    let Some(mut st) = self.lock_for(account) else {
                        return;
                    };
                    st.growth.ref_checking = false;
                    st.growth.ref_error = Some(ref_failure_of_client(&error));
                }
                self.publish_growth();
            }
        }
    }
}
