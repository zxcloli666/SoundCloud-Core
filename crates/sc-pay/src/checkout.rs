use uuid::Uuid;

use crate::chooser::{PurchaseRequest, derive_chooser, purchase_now};
use crate::error::{ClientError, PayOrderFailure, order_failure_of_client, trial_refusal_of_code};
use crate::link_views::{PayCardLinkPhase, PayNotice, PaySbpLinkPhase};
use crate::shop::{ShopCheckoutBody, ShopProductKind};
use crate::state::{ActiveOrderRequest, Pay, PayState, ShopOrderRequest, stop};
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

    pub async fn shop_checkout(
        &self,
        product_kind: ShopProductKind,
        product_ref: Option<String>,
        method: PayMethodId,
    ) {
        self.place_order_request(
            ActiveOrderRequest::Shop(ShopOrderRequest {
                product_kind,
                product_ref,
                method,
            }),
            0,
        )
        .await;
    }

    pub async fn checkout_retry(&self) {
        let last = {
            let st = self.lock();
            st.tasks.active_order.clone().or_else(|| {
                st.chooser
                    .last_purchase
                    .clone()
                    .map(ActiveOrderRequest::Star)
            })
        };
        if let Some(req) = last {
            self.place_order_request(req, 0).await;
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
        let (relink, was_shop) = {
            let mut st = self.lock();
            let relink = st.order.relink;
            let was_shop = st.order.shop || st.tasks.is_shop();
            let was_trial = !was_shop && st.chooser.last_purchase.as_ref().is_some_and(|p| p.trial);
            stop(&mut st.tasks.order_poll);
            stop(&mut st.tasks.order_confirm);
            stop(&mut st.tasks.order_script);
            st.tasks.order_gen += 1;
            st.tasks.confirm_target = None;
            st.tasks.confirm_opened_url = None;
            st.tasks.opened_checkout_url = None;
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.tasks.tried_steps.clear();
            st.tasks.current_step = None;
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = None;
            st.tasks.active_order = None;
            st.tasks.shop_paying = false;
            if !was_shop {
                st.chooser.paying = false;
                st.chooser.pay_error = None;
                st.chooser.continue_until = None;
                st.chooser.step = if was_trial {
                    PayStep::Trial
                } else {
                    PayStep::Method
                };
            }
            st.order = PayOrderView::default();
            (relink, was_shop)
        };
        self.0.runner.close();
        if !was_shop {
            self.publish_chooser();
        }
        self.publish_order();
        if !was_shop && relink && self.0.auth.logged_in() {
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
            let tier = if renewal.tier.is_shared() || renewal.plan_id.is_some() {
                renewal.tier
            } else {
                st.shared
                    .owner
                    .as_ref()
                    .map_or(PayTierId::Solo, |owner| owner.tier)
            };
            let pool = if tier.is_shared() {
                st.plans
                    .shared
                    .iter()
                    .find(|s| s.tier == tier)
                    .map_or(st.plans.plans.as_slice(), |s| s.plans.as_slice())
            } else {
                st.plans.plans.as_slice()
            };
            let plan = renewal
                .plan_id
                .as_deref()
                .and_then(|id| pool.iter().find(|p| p.id == id))
                .or_else(|| pool.iter().find(|p| p.period_days == renewal.period_days))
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
        self.place_order_request(ActiveOrderRequest::Star(purchase), qr_refreshes)
            .await;
    }

    pub(crate) async fn place_order_request(&self, request: ActiveOrderRequest, qr_refreshes: u8) {
        let is_shop = matches!(request, ActiveOrderRequest::Shop(_));
        let Some(generation) =
            self.begin_order_request(qr_refreshes, Some(request.clone()), is_shop)
        else {
            return;
        };

        match request {
            ActiveOrderRequest::Star(purchase) => {
                let body = CheckoutBody {
                    plan_id: purchase.plan_id.clone(),
                    method: purchase.method,
                    recurring: purchase.recurring,
                    idempotency_key: Uuid::new_v4().to_string(),
                    gift: (purchase.own && purchase.gift).then_some(true),
                    tier: purchase.tier.is_shared().then_some(purchase.tier),
                    ref_code: purchase.own.then_some(purchase.ref_code).flatten(),
                    offer_id: purchase.own.then_some(purchase.offer_id).flatten(),
                    trial: purchase.trial.then_some(true),
                    device_id: purchase
                        .trial
                        .then(|| self.0.client.device_id().map(String::from))
                        .flatten(),
                    source_pay: self.0.client.source_pay().map(String::from),
                };
                let result = self.0.client.checkout(&body).await;
                self.finish_order_request(
                    generation,
                    result,
                    qr_refreshes,
                    purchase.trial,
                    purchase.own,
                    false,
                )
                .await;
            }
            ActiveOrderRequest::Shop(shop) => {
                let body = ShopCheckoutBody {
                    product_kind: shop.product_kind,
                    product_ref: shop.product_ref,
                    method: shop.method,
                    idempotency_key: Some(Uuid::new_v4().to_string()),
                    source_pay: self.0.client.source_pay().map(String::from),
                };
                let result = self.0.client.shop_checkout(&body).await;
                self.finish_order_request(generation, result, qr_refreshes, false, true, true)
                    .await;
            }
        }
    }

    pub(crate) fn begin_order(
        &self,
        qr_refreshes: u8,
        last_purchase: Option<PurchaseRequest>,
    ) -> Option<u64> {
        self.begin_order_request(
            qr_refreshes,
            last_purchase.map(ActiveOrderRequest::Star),
            false,
        )
    }

    fn begin_order_request(
        &self,
        qr_refreshes: u8,
        request: Option<ActiveOrderRequest>,
        is_shop: bool,
    ) -> Option<u64> {
        let generation = {
            let mut st = self.lock();
            if is_shop {
                if st.tasks.shop_paying {
                    return None;
                }
            } else if st.chooser.paying {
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
            st.tasks.tried_steps.clear();
            st.tasks.current_step = None;
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = None;
            st.tasks.active_order = request.clone();
            if is_shop {
                st.tasks.shop_paying = true;
            } else {
                st.chooser.paying = true;
                st.chooser.pay_error = None;
                if let Some(ActiveOrderRequest::Star(purchase)) = request {
                    st.chooser.last_purchase = Some(purchase);
                }
            }
            st.order = PayOrderView {
                phase: if qr_refreshes > 0 {
                    PayOrderPhase::Refreshing
                } else {
                    PayOrderPhase::Creating
                },
                qr_refreshes,
                shop: is_shop,
                ..PayOrderView::default()
            };
            st.tasks.order_gen
        };
        self.0.runner.close();
        if !is_shop {
            self.publish_chooser();
        }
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
        is_shop: bool,
    ) {
        match result {
            Ok(order) => {
                if self.lock().tasks.order_gen != generation {
                    return;
                }
                let first_is_qr = matches!(order.action, Some(OrderActionPayload::Qr { .. }));
                {
                    let mut st = self.lock();
                    if st.tasks.order_gen != generation {
                        return;
                    }
                    if is_shop {
                        st.tasks.shop_paying = false;
                    } else {
                        st.chooser.paying = false;
                        st.chooser.step = PayStep::Pay;
                    }
                }
                if !is_shop {
                    self.publish_chooser();
                }
                let terminal =
                    self.apply_order(generation, order.clone(), qr_refreshes, first_is_qr);
                if terminal {
                    self.handle_terminal_order(
                        generation,
                        &order,
                        first_is_qr,
                        qr_refreshes,
                        is_shop,
                    )
                    .await;
                    return;
                }
                self.spawn_order_poll(
                    generation,
                    order.order_id,
                    order.expires_at,
                    first_is_qr,
                    qr_refreshes,
                    is_shop,
                );
            }
            Err(error) => {
                if !is_shop
                    && trial
                    && let Some(refusal) = trial_refusal_of_code(error.code())
                {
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
                let needs_binds = !is_shop
                    && matches!(
                        failure,
                        PayOrderFailure::BindNeeded | PayOrderFailure::Relink
                    );
                {
                    let mut st = self.lock();
                    if st.tasks.order_gen != generation {
                        return;
                    }
                    if is_shop {
                        st.tasks.shop_paying = false;
                    } else {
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
                    }
                    st.order = PayOrderView {
                        phase: PayOrderPhase::Failed,
                        failure: Some(failure),
                        relink: !is_shop && failure == PayOrderFailure::Relink,
                        qr_refreshes,
                        shop: is_shop,
                        ..PayOrderView::default()
                    };
                }
                if !is_shop {
                    self.publish_chooser();
                }
                self.publish_order();
                if needs_binds {
                    self.refresh_binds().await;
                }
                if !is_shop && !own {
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
