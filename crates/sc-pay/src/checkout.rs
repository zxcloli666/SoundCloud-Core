use uuid::Uuid;

use crate::chooser::{PurchaseRequest, derive_chooser, purchase_now};
use crate::error::{ClientError, PayOrderFailure, order_failure_of_client, trial_refusal_of_code};
use crate::link_views::{PayCardLinkPhase, PayNotice, PaySbpLinkPhase};
use crate::state::{Pay, PayState, stop};
use crate::types::{PayBindFlow, PayMethodId, PayRecipient, PayStep, PayTierId};
use crate::views::{PayOrderPhase, PayOrderView};
use crate::wire::{CheckoutBody, OrderActionPayload, OrderPayload};

impl Pay {
    pub async fn checkout(&self) {
        let (needs_link, method_and_flow, purchase, can_pay) = {
            let st = self.lock();
            let env = self.chooser_env(&st);
            let view = derive_chooser(&st.chooser, &env);
            if view.paying || env.is_shared_member || link_in_flight(&st) {
                return;
            }
            let flow = view.method_id.and_then(|id| {
                st.plans
                    .methods
                    .iter()
                    .find(|m| m.id == id)
                    .and_then(|m| m.bind.as_ref().map(|b| (id, b.flow)))
            });
            (
                view.needs_link,
                flow,
                purchase_now(&st.chooser, &env),
                view.can_pay,
            )
        };
        if needs_link && let Some((method, flow)) = method_and_flow {
            match flow {
                PayBindFlow::Qr => self.start_sbp_link(method, false, true).await,
                PayBindFlow::CardForm => self.start_card_link(method, false, true).await,
            }
            return;
        }
        if can_pay && let Some(purchase) = purchase {
            self.place_order(purchase, 0).await;
        }
    }

    pub async fn checkout_once(&self) {
        let purchase = {
            let mut st = self.lock();
            st.chooser.renew_pref = Some(false);
            st.chooser.step = PayStep::Method;
            let env = self.chooser_env(&st);
            purchase_now(&st.chooser, &env)
                .filter(|_| !env.is_shared_member)
                .map(|mut p| {
                    p.recurring = false;
                    p
                })
        };
        self.publish_chooser();
        if let Some(purchase) = purchase {
            self.place_order(purchase, 0).await;
        }
    }

    pub async fn checkout_retry(&self) {
        let last = self.lock().chooser.last_purchase.clone();
        if let Some(purchase) = last {
            self.place_order(purchase, 0).await;
        }
    }

    pub async fn trial_checkout(&self, method: PayMethodId) {
        let blocked = {
            let st = self.lock();
            st.chooser.paying
                || st.shared.role == crate::shared_types::PaySharedRole::Member
                || link_in_flight(&st)
        };
        if blocked {
            return;
        }
        let purchase = PurchaseRequest {
            plan_id: "m1".to_string(),
            method,
            recurring: true,
            own: true,
            gift: false,
            tier: PayTierId::Solo,
            ref_code: None,
            offer_id: None,
            trial: true,
        };
        self.place_order(purchase, 0).await;
    }

    pub async fn checkout_cancel(&self) {
        let relink = {
            let mut st = self.lock();
            let relink = st.order.relink;
            let was_trial = st.chooser.last_purchase.as_ref().is_some_and(|p| p.trial);
            stop(&mut st.tasks.order_poll);
            stop(&mut st.tasks.order_confirm);
            stop(&mut st.tasks.order_script);
            st.tasks.order_gen += 1;
            st.tasks.confirm_target = None;
            st.tasks.confirm_opened_url = None;
            st.tasks.opened_checkout_url = None;
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.chooser.paying = false;
            st.chooser.pay_error = None;
            st.chooser.continue_until = None;
            st.chooser.step = if was_trial {
                PayStep::Trial
            } else {
                PayStep::Method
            };
            st.order = PayOrderView::default();
            relink
        };
        self.0.runner.close();
        self.publish_chooser();
        self.publish_order();
        if relink && self.0.auth.logged_in() {
            self.refresh_binds().await;
        }
    }

    pub async fn confirm_renewal(&self) {
        if !self.lock().plans.loaded {
            self.refresh_plans().await;
        }
        let purchase = {
            let mut st = self.lock();
            let Some(renewal) = st.subscription.renewal.clone() else {
                return;
            };
            let tier = st
                .shared
                .owner
                .as_ref()
                .map_or(PayTierId::Solo, |owner| owner.tier);
            let pool = if tier.is_shared() {
                st.plans
                    .shared
                    .iter()
                    .find(|s| s.tier == tier)
                    .map_or(st.plans.plans.as_slice(), |s| s.plans.as_slice())
            } else {
                st.plans.plans.as_slice()
            };
            let plan = pool
                .iter()
                .find(|p| p.period_days == renewal.period_days)
                .or_else(|| pool.iter().find(|p| p.months == 1))
                .cloned();
            let Some(plan) = plan else {
                drop(st);
                self.notify(PayNotice::CheckoutFailed {
                    error: PayOrderFailure::Generic,
                });
                return;
            };
            st.chooser.tier = tier;
            st.chooser.recipient = PayRecipient::SelfPass;
            st.chooser.plan_id = Some(plan.id.clone());
            st.chooser.method_id = Some(renewal.method);
            PurchaseRequest {
                plan_id: plan.id,
                method: renewal.method,
                recurring: true,
                own: false,
                gift: false,
                tier,
                ref_code: None,
                offer_id: None,
                trial: false,
            }
        };
        self.publish_chooser();
        self.place_order(purchase, 0).await;
    }

    pub async fn confirm_reopen(&self) {
        let (generation, target) = {
            let st = self.lock();
            let target = st
                .tasks
                .confirm_target
                .as_ref()
                .map(|t| (t.url.clone(), t.bundle.clone()));
            (st.tasks.order_gen, target)
        };
        if let Some((url, bundle)) = target {
            self.launch_confirm_window(generation, url, bundle);
        }
    }

    pub(crate) async fn place_order(&self, purchase: PurchaseRequest, qr_refreshes: u8) {
        let Some(generation) = self.begin_order(qr_refreshes, Some(purchase.clone())) else {
            return;
        };

        let body = CheckoutBody {
            plan_id: purchase.plan_id.clone(),
            method: purchase.method,
            recurring: purchase.recurring,
            idempotency_key: Uuid::new_v4().to_string(),
            gift: (purchase.own && purchase.gift).then_some(true),
            tier: (purchase.own && purchase.tier.is_shared()).then_some(purchase.tier),
            ref_code: purchase.own.then_some(purchase.ref_code).flatten(),
            offer_id: purchase.own.then_some(purchase.offer_id).flatten(),
            trial: purchase.trial.then_some(true),
            device_id: purchase
                .trial
                .then(|| self.0.client.device_id().map(String::from))
                .flatten(),
        };
        let result = self.0.client.checkout(&body).await;
        self.finish_order_request(
            generation,
            result,
            qr_refreshes,
            purchase.trial,
            purchase.own,
        )
        .await;
    }

    pub(crate) fn begin_order(
        &self,
        qr_refreshes: u8,
        last_purchase: Option<PurchaseRequest>,
    ) -> Option<u64> {
        let generation = {
            let mut st = self.lock();
            if st.chooser.paying {
                return None;
            }
            stop(&mut st.tasks.order_poll);
            stop(&mut st.tasks.order_confirm);
            stop(&mut st.tasks.order_script);
            st.tasks.order_gen += 1;
            st.tasks.confirm_target = None;
            st.tasks.confirm_opened_url = None;
            st.tasks.opened_checkout_url = None;
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.chooser.paying = true;
            st.chooser.pay_error = None;
            if let Some(purchase) = last_purchase {
                st.chooser.last_purchase = Some(purchase);
            }
            st.order = PayOrderView {
                phase: if qr_refreshes > 0 {
                    PayOrderPhase::Refreshing
                } else {
                    PayOrderPhase::Creating
                },
                qr_refreshes,
                ..PayOrderView::default()
            };
            st.tasks.order_gen
        };
        self.0.runner.close();
        self.publish_chooser();
        self.publish_order();
        Some(generation)
    }

    pub(crate) async fn finish_order_request(
        &self,
        generation: u64,
        result: Result<OrderPayload, ClientError>,
        qr_refreshes: u8,
        trial: bool,
        own: bool,
    ) {
        match result {
            Ok(order) => {
                if self.lock().tasks.order_gen != generation {
                    return;
                }
                let first_is_qr = matches!(order.action, Some(OrderActionPayload::Qr { .. }));
                {
                    let mut st = self.lock();
                    st.chooser.paying = false;
                    st.chooser.step = PayStep::Pay;
                }
                self.publish_chooser();
                let terminal =
                    self.apply_order(generation, order.clone(), qr_refreshes, first_is_qr);
                if terminal {
                    self.handle_terminal_order(generation, &order, first_is_qr, qr_refreshes)
                        .await;
                    return;
                }
                self.spawn_order_poll(
                    generation,
                    order.order_id,
                    order.expires_at,
                    first_is_qr,
                    qr_refreshes,
                );
            }
            Err(error) => {
                if trial && let Some(refusal) = trial_refusal_of_code(error.code()) {
                    {
                        let mut st = self.lock();
                        if st.tasks.order_gen != generation {
                            return;
                        }
                        st.chooser.paying = false;
                        st.chooser.trial_blocked = Some(refusal);
                        st.chooser.step = PayStep::Trial;
                        st.order = PayOrderView::default();
                    }
                    self.publish_chooser();
                    self.publish_order();
                    self.sync_after_entitlement_change(false).await;
                    return;
                }
                let failure = order_failure_of_client(&error);
                let needs_binds = matches!(
                    failure,
                    PayOrderFailure::BindNeeded | PayOrderFailure::Relink
                );
                {
                    let mut st = self.lock();
                    if st.tasks.order_gen != generation {
                        return;
                    }
                    st.chooser.paying = false;
                    st.chooser.pay_error = Some(failure);
                    if st.chooser.step == PayStep::Pay {
                        st.chooser.step = if trial {
                            PayStep::Trial
                        } else {
                            PayStep::Method
                        };
                    }
                    if !own {
                        st.chooser.step = PayStep::Manage;
                    }
                    st.order = PayOrderView {
                        phase: PayOrderPhase::Failed,
                        failure: Some(failure),
                        relink: failure == PayOrderFailure::Relink,
                        qr_refreshes,
                        ..PayOrderView::default()
                    };
                }
                self.publish_chooser();
                self.publish_order();
                if needs_binds {
                    self.refresh_binds().await;
                }
                if !own {
                    self.notify(PayNotice::CheckoutFailed { error: failure });
                }
            }
        }
    }
}

pub(crate) fn link_in_flight(st: &PayState) -> bool {
    matches!(
        st.card_link.phase,
        PayCardLinkPhase::Starting | PayCardLinkPhase::Form | PayCardLinkPhase::Working
    ) || matches!(
        st.sbp_link.phase,
        PaySbpLinkPhase::Starting | PaySbpLinkPhase::Waiting
    )
}
