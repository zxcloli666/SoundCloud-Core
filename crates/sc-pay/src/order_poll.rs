use std::sync::{Arc, Weak};

use crate::error::PayOrderFailure;
use crate::order_apply::refreshes_qr;
use crate::shared_types::PaySharedRole;
use crate::state::{ActiveOrderRequest, Inner, Pay, PayState, stop};
use crate::types::{PayOrderStatus, PayStep, PayTierId};
use crate::views::{PayOrderActionView, PayOrderPhase};
use crate::wire::OrderPayload;

pub const ORDER_POLL_MS: u64 = 2_500;
pub const QR_REFRESH_CAP: u8 = 3;

impl Pay {
    pub(crate) fn spawn_order_poll(
        &self,
        generation: u64,
        order_id: String,
        expires_at: Option<i64>,
        first_is_qr: bool,
        qr_refreshes: u8,
        is_shop: bool,
    ) {
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.clock.clone();
        let handle = self.0.runtime.spawn(async move {
            let mut expires_at = expires_at;
            loop {
                let wait = {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    Pay(inner, None).poll_wait(expires_at)
                };
                clock.sleep(wait).await;
                let (client, timed) = {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let pay = Pay(inner, None);
                    if pay.lock().tasks.order_gen != generation {
                        return;
                    }
                    let timed = matches!(
                        pay.lock().order.action,
                        Some(PayOrderActionView::Qr { .. } | PayOrderActionView::Open { .. })
                    );
                    (pay.0.client.clone(), timed)
                };
                let fetched = client.order_for(is_shop, &order_id).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let pay = Pay(inner, None);
                if pay.lock().tasks.order_gen != generation {
                    return;
                }
                if let Ok(order) = fetched {
                    expires_at = order.expires_at.or(expires_at);
                    if pay.apply_order(generation, order.clone(), qr_refreshes, first_is_qr) {
                        drop(pay);
                        Pay::handle_terminal_order_weak(
                            weak,
                            generation,
                            &order,
                            first_is_qr,
                            qr_refreshes,
                            is_shop,
                        )
                        .await;
                        return;
                    }
                }
                if timed && pay.expired(expires_at) {
                    pay.handle_client_expired(generation, first_is_qr, qr_refreshes)
                        .await;
                    return;
                }
            }
        });
        self.lock().tasks.order_poll = Some(handle.abort_handle());
    }

    fn poll_wait(&self, expires_at: Option<i64>) -> u64 {
        let left = expires_at.map(|at| at.saturating_mul(1_000) - self.0.clock.now_ms() as i64);
        match left {
            Some(ms) if ms > 0 => (ms as u64).min(ORDER_POLL_MS),
            _ => ORDER_POLL_MS,
        }
    }

    fn expired(&self, expires_at: Option<i64>) -> bool {
        expires_at.is_some_and(|at| self.0.clock.now_secs() >= at)
    }

    pub(crate) async fn handle_terminal_order_weak(
        weak: Weak<Inner>,
        generation: u64,
        order: &OrderPayload,
        first_is_qr: bool,
        qr_refreshes: u8,
        is_shop: bool,
    ) {
        let (granted, refresh_shared) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            let refresh_shared = {
                let mut st = pay.lock();
                if st.tasks.order_gen != generation {
                    return;
                }
                stop(&mut st.tasks.order_confirm);
                stop(&mut st.tasks.order_script);
                st.tasks.confirm_target = None;
                st.tasks.script_order_id = None;
                st.tasks.script_fallback_url = None;
                st.tasks.tried_steps.clear();
                st.tasks.current_step = None;
                st.tasks.fallback_in_flight = false;
                st.tasks.fallback_override_order_id = None;
                should_refresh_shared(&st, order)
            };
            pay.0.runner.close();

            if order.status == PayOrderStatus::Granted {
                if !is_shop {
                    {
                        let mut st = pay.lock();
                        if st.tasks.order_gen != generation {
                            return;
                        }
                        st.chooser.step = PayStep::Success;
                        st.chooser.continue_until = None;
                    }
                    pay.publish_chooser();
                }
                (true, refresh_shared)
            } else {
                (false, refresh_shared)
            }
        };

        if granted {
            if is_shop {
                return;
            }
            if order.gift {
                if let Some(inner) = weak.upgrade() {
                    Pay(inner, None).refresh_gifts().await;
                }
            } else {
                Pay::sync_after_entitlement_change_weak(weak, refresh_shared).await;
            }
            return;
        }

        if refreshes_qr(order, first_is_qr, qr_refreshes)
            && let Some(inner) = weak.upgrade()
        {
            Pay(inner, None).refresh_qr(generation, qr_refreshes).await;
        }
    }

    pub(crate) async fn handle_terminal_order(
        &self,
        generation: u64,
        order: &OrderPayload,
        first_is_qr: bool,
        qr_refreshes: u8,
        is_shop: bool,
    ) {
        let refresh_shared = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            stop(&mut st.tasks.order_confirm);
            stop(&mut st.tasks.order_script);
            st.tasks.confirm_target = None;
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.tasks.tried_steps.clear();
            st.tasks.current_step = None;
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = None;
            should_refresh_shared(&st, order)
        };
        self.0.runner.close();

        if order.status == PayOrderStatus::Granted {
            if is_shop {
                return;
            }
            {
                let mut st = self.lock();
                if st.tasks.order_gen != generation {
                    return;
                }
                st.chooser.step = PayStep::Success;
                st.chooser.continue_until = None;
            }
            self.publish_chooser();
            if order.gift {
                self.refresh_gifts().await;
            } else {
                self.sync_after_entitlement_change(refresh_shared).await;
            }
            return;
        }

        if refreshes_qr(order, first_is_qr, qr_refreshes) {
            self.refresh_qr(generation, qr_refreshes).await;
        }
    }

    async fn handle_client_expired(&self, generation: u64, first_is_qr: bool, qr_refreshes: u8) {
        let script_can_refresh = {
            let st = self.lock();
            st.tasks.order_gen == generation
                && st.tasks.script_order_id.is_some()
                && matches!(
                    st.order.action,
                    Some(PayOrderActionView::Qr {
                        can_refresh: true,
                        ..
                    })
                )
        };
        if script_can_refresh {
            self.refresh_order_qr().await;
            return;
        }
        if first_is_qr
            && qr_refreshes < QR_REFRESH_CAP
            && self.refresh_qr(generation, qr_refreshes).await
        {
            return;
        }
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.order.phase = PayOrderPhase::Failed;
            st.order.action = None;
            st.order.failure = Some(PayOrderFailure::Expired);
            if let Some(order) = &mut st.order.order {
                order.status = PayOrderStatus::Expired;
                order.reason = Some("expired".to_string());
            }
        }
        self.publish_order();
    }

    pub(crate) async fn refresh_qr(&self, generation: u64, qr_refreshes: u8) -> bool {
        let last = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return false;
            }
            st.tasks.order_poll = None;
            st.tasks.active_order.clone().or_else(|| {
                st.chooser
                    .last_purchase
                    .clone()
                    .map(ActiveOrderRequest::Star)
            })
        };
        let Some(req) = last else {
            return false;
        };
        Box::pin(self.place_order_request(req, qr_refreshes + 1)).await;
        true
    }
}

fn should_refresh_shared(st: &PayState, order: &OrderPayload) -> bool {
    PayTierId::parse(&order.tier).is_shared()
        || st.shared.role != PaySharedRole::None
        || st.shared.owner.is_some()
        || st.shared.member_of.is_some()
        || st.subscription.renewal.is_some()
        || st.subscription.paused_renewal.is_some()
}
