use sc_pay_card::acceptable_page;

use crate::error::PayOrderFailure;
use crate::format::qr_matrix;
use crate::order_confirm::{order_summary, terminal_view};
use crate::state::{ConfirmTarget, Pay, stop};
use crate::types::{PayOrderStatus, PayStep, PayTierId};
use crate::views::{PayConfirmState, PayOrderActionView, PayOrderPhase, PayOrderView};
use crate::wire::{OrderActionPayload, OrderPayload};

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
    ) {
        let pay = self.detached();
        let handle = self.0.runtime.spawn(async move {
            let mut expires_at = expires_at;
            loop {
                pay.0.clock.sleep(pay.poll_wait(expires_at)).await;
                if pay.lock().tasks.order_gen != generation {
                    return;
                }
                let timed = matches!(
                    pay.lock().order.action,
                    Some(PayOrderActionView::Qr { .. } | PayOrderActionView::Open { .. })
                );
                if let Ok(order) = pay.0.client.order(&order_id).await {
                    if pay.lock().tasks.order_gen != generation {
                        return;
                    }
                    expires_at = order.expires_at.or(expires_at);
                    if pay.apply_order(generation, order.clone(), qr_refreshes, first_is_qr) {
                        pay.handle_terminal_order(generation, &order, first_is_qr, qr_refreshes)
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

    pub(crate) fn apply_order(
        &self,
        generation: u64,
        order: OrderPayload,
        qr_refreshes: u8,
        first_is_qr: bool,
    ) -> bool {
        let mut auto_open_url: Option<String> = None;
        let mut launch_confirm: Option<(String, sc_pay_card::Bundle)> = None;
        let can_pay_once = self.0.slices.chooser.read(|c| c.can_once);
        let summary = order_summary(&order);
        let terminal = order.status.is_terminal();
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return true;
            }
            if terminal {
                if refreshes_qr(&order, first_is_qr, qr_refreshes) {
                    return true;
                }
                st.order = terminal_view(&order, summary, qr_refreshes, can_pay_once);
            } else {
                let (phase, action) = match order.action {
                    Some(OrderActionPayload::Qr { qr, url }) => {
                        let matrix = qr_matrix(&qr);
                        (
                            PayOrderPhase::Waiting,
                            Some(PayOrderActionView::Qr {
                                payload: qr,
                                matrix,
                                url: url.filter(|link| acceptable_page(link)),
                            }),
                        )
                    }
                    Some(OrderActionPayload::Open { url, alt }) if acceptable_page(&url) => {
                        let mut alt = if alt.is_empty() {
                            match &st.order.action {
                                Some(PayOrderActionView::Open { alt: kept, .. })
                                    if st.order.order.as_ref().map(|o| &o.order_id)
                                        == Some(&summary.order_id) =>
                                {
                                    kept.clone()
                                }
                                _ => alt,
                            }
                        } else {
                            alt
                        };
                        alt.retain(|link| acceptable_page(&link.url));
                        if st.tasks.opened_checkout_url.as_deref() != Some(url.as_str()) {
                            st.tasks.opened_checkout_url = Some(url.clone());
                            auto_open_url = Some(url.clone());
                        }
                        (
                            PayOrderPhase::Waiting,
                            Some(PayOrderActionView::Open { url, alt }),
                        )
                    }
                    Some(OrderActionPayload::Wait) => (
                        PayOrderPhase::Waiting,
                        Some(PayOrderActionView::Wait { charging: true }),
                    ),
                    Some(OrderActionPayload::Confirm { url, bundle }) => {
                        let state = match (&st.order.action, st.tasks.confirm_opened_url.as_deref())
                        {
                            (Some(PayOrderActionView::Confirm { state }), Some(seen))
                                if seen == url =>
                            {
                                *state
                            }
                            _ => PayConfirmState::Opening,
                        };
                        if st.tasks.confirm_opened_url.as_deref() != Some(url.as_str()) {
                            st.tasks.confirm_opened_url = Some(url.clone());
                            st.tasks.confirm_target = Some(ConfirmTarget {
                                url: url.clone(),
                                bundle: bundle.clone(),
                            });
                            launch_confirm = Some((url, bundle));
                        }
                        (
                            PayOrderPhase::Confirming,
                            Some(PayOrderActionView::Confirm { state }),
                        )
                    }
                    Some(OrderActionPayload::Open { .. } | OrderActionPayload::Unknown) | None => (
                        PayOrderPhase::Waiting,
                        Some(PayOrderActionView::Wait { charging: false }),
                    ),
                };
                st.order = PayOrderView {
                    phase,
                    order: Some(summary),
                    action,
                    failure: None,
                    relink: false,
                    qr_refreshes,
                    can_pay_once,
                };
            }
        }
        self.publish_order();
        if let Some(url) = auto_open_url {
            let _ = self.0.opener.open_url(&url);
        }
        if let Some((url, bundle)) = launch_confirm {
            self.launch_confirm_window(generation, url, bundle);
        }
        terminal
    }

    pub(crate) async fn handle_terminal_order(
        &self,
        generation: u64,
        order: &OrderPayload,
        first_is_qr: bool,
        qr_refreshes: u8,
    ) {
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            stop(&mut st.tasks.order_confirm);
            st.tasks.confirm_target = None;
        }
        self.0.runner.close();

        if order.status == PayOrderStatus::Granted {
            {
                let mut st = self.lock();
                if st.tasks.order_gen != generation {
                    return;
                }
                st.chooser.step = PayStep::Success;
            }
            self.publish_chooser();
            if order.gift {
                self.refresh_gifts().await;
            } else {
                self.sync_after_entitlement_change(PayTierId::parse(&order.tier).is_shared())
                    .await;
            }
            return;
        }

        if refreshes_qr(order, first_is_qr, qr_refreshes) {
            self.refresh_qr(generation, qr_refreshes).await;
        }
    }

    async fn handle_client_expired(&self, generation: u64, first_is_qr: bool, qr_refreshes: u8) {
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

    async fn refresh_qr(&self, generation: u64, qr_refreshes: u8) -> bool {
        let last = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return false;
            }
            st.tasks.order_poll = None;
            st.chooser.last_purchase.clone()
        };
        let Some(purchase) = last else {
            return false;
        };
        Box::pin(self.place_order(purchase, qr_refreshes + 1)).await;
        true
    }
}

fn refreshes_qr(order: &OrderPayload, first_is_qr: bool, qr_refreshes: u8) -> bool {
    first_is_qr
        && order.status != PayOrderStatus::Granted
        && order.reason.as_deref() != Some("aborted")
        && qr_refreshes < QR_REFRESH_CAP
}
