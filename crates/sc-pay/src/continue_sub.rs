use crate::checkout::link_in_flight;
use crate::shared_types::PaySharedRole;
use crate::state::Pay;
use crate::types::{PayBindFlow, PayContinueMode, PayMethodId, PayRecipient, PayStep, PayTierId};
use crate::wire::ContinueRequest;

impl Pay {
    pub async fn continue_subscription(&self, method_override: Option<PayMethodId>) {
        let (blocked, plan, fallback_method, own) = {
            let st = self.lock();
            let blocked =
                st.chooser.paying || st.shared.role == PaySharedRole::Member || link_in_flight(&st);
            let renewal = st.subscription.renewal.as_ref();
            let plan = renewal.and_then(|r| r.continue_plan.clone());
            let fallback_method = renewal.map(|r| r.method);
            let own = st.chooser.step != PayStep::Manage;
            (blocked, plan, fallback_method, own)
        };
        if blocked {
            return;
        }

        if let Some(method) = method_override {
            {
                let mut st = self.lock();
                if st.chooser.continue_until.is_none() {
                    st.chooser.continue_until = plan.as_ref().map(|p| p.preserve_until);
                }
            }
            self.submit_continue(Some(method), own).await;
            return;
        }

        let Some(plan) = plan else {
            return;
        };

        match plan.mode {
            PayContinueMode::Rebind => {
                let Some(method) = plan.method.or(fallback_method) else {
                    return;
                };
                if !self.lock().plans.loaded {
                    self.refresh_plans().await;
                }
                let flow = self
                    .lock()
                    .plans
                    .methods
                    .iter()
                    .find(|m| m.id == method)
                    .and_then(|m| m.bind.as_ref().map(|b| b.flow));
                match flow {
                    Some(PayBindFlow::Qr) => self.start_sbp_link(method, false, false).await,
                    Some(PayBindFlow::CardForm) => self.start_card_link(method, false, false).await,
                    None if method == PayMethodId::Sbp => {
                        self.start_sbp_link(method, false, false).await
                    }
                    None => self.start_card_link(method, false, false).await,
                }
            }
            PayContinueMode::ChooseMethod => {
                {
                    let mut st = self.lock();
                    st.chooser.continue_until = Some(plan.preserve_until);
                    st.chooser.step = PayStep::Overview;
                    st.chooser.tier = PayTierId::Solo;
                    st.chooser.recipient = PayRecipient::SelfPass;
                    st.chooser.renew_pref = Some(true);
                    st.chooser.plan_id = Some("m1".to_string());
                    st.chooser.pay_error = None;
                }
                self.publish_chooser();
            }
            PayContinueMode::BindZero | PayContinueMode::PrepayExtend => {
                {
                    let mut st = self.lock();
                    st.chooser.continue_until = Some(plan.preserve_until);
                }
                self.submit_continue(plan.method, own).await;
            }
        }
    }

    async fn submit_continue(&self, method: Option<PayMethodId>, own: bool) {
        let Some(generation) = self.begin_order(0, None) else {
            return;
        };
        let req = ContinueRequest {
            method,
            device_id: self.0.client.device_id().map(String::from),
            source_pay: self.0.client.source_pay().map(String::from),
        };
        let result = self.0.client.continue_subscription(&req).await;
        self.finish_order_request(generation, result, 0, false, own, false)
            .await;
    }
}
