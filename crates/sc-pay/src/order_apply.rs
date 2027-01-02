use sc_pay_card::acceptable_page;

use crate::format::qr_matrix;
use crate::order_confirm::{order_summary, terminal_view};
use crate::order_poll::QR_REFRESH_CAP;
use crate::state::{ConfirmTarget, Pay};
use crate::types::PayOrderStatus;
use crate::views::{PayConfirmState, PayOrderActionView, PayOrderPhase, PayOrderView};
use crate::wire::{OrderActionPayload, OrderPayload};

impl Pay {
    pub(crate) fn apply_order(
        &self,
        generation: u64,
        order: OrderPayload,
        qr_refreshes: u8,
        first_is_qr: bool,
    ) -> bool {
        let mut auto_open_url: Option<String> = None;
        let mut launch_confirm: Option<(String, sc_pay_card::Bundle)> = None;
        let mut launch_script: Option<(String, sc_pay_card::Bundle, serde_json::Value)> = None;
        let chooser_can_once = self.0.slices.chooser.read(|c| c.can_once);
        let summary = order_summary(&order);
        let terminal = order.status.is_terminal();
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return true;
            }
            let is_shop = st.tasks.is_shop() || order.product_kind.is_some();
            let can_pay_once = !is_shop && chooser_can_once;
            if terminal {
                if refreshes_qr(&order, first_is_qr, qr_refreshes) {
                    return true;
                }
                st.order = terminal_view(&order, summary, qr_refreshes, can_pay_once, is_shop);
            } else {
                let keep_fallback_override = st.tasks.fallback_override_order_id.as_deref()
                    == Some(summary.order_id.as_str());
                let (phase, action, fallback_available) = if keep_fallback_override {
                    (
                        st.order.phase,
                        st.order.action.clone(),
                        st.order.fallback_available,
                    )
                } else {
                    if let Some(step) = order.step.clone() {
                        st.tasks.current_step = Some(step);
                    }
                    let (phase, action) = match order.action {
                        Some(OrderActionPayload::Qr { qr, url }) => {
                            let matrix = qr_matrix(&qr);
                            (
                                PayOrderPhase::Waiting,
                                Some(PayOrderActionView::Qr {
                                    payload: qr,
                                    matrix,
                                    url: url.filter(|link| acceptable_page(link)),
                                    can_refresh: false,
                                    expires_at: None,
                                }),
                            )
                        }
                        Some(OrderActionPayload::Run { bundle, params }) => {
                            if st.tasks.script_order_id.as_deref()
                                == Some(summary.order_id.as_str())
                            {
                                (st.order.phase, st.order.action.clone())
                            } else {
                                st.tasks.script_order_id = Some(summary.order_id.clone());
                                launch_script = Some((summary.order_id.clone(), bundle, params));
                                (
                                    PayOrderPhase::Waiting,
                                    Some(PayOrderActionView::Wait { charging: false }),
                                )
                            }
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
                            let state =
                                match (&st.order.action, st.tasks.confirm_opened_url.as_deref()) {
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
                        Some(OrderActionPayload::Open { .. } | OrderActionPayload::Unknown)
                        | None => (
                            PayOrderPhase::Waiting,
                            Some(PayOrderActionView::Wait { charging: false }),
                        ),
                    };
                    (phase, action, order.fallback_available)
                };
                st.order = PayOrderView {
                    phase,
                    order: Some(summary),
                    action,
                    failure: None,
                    relink: false,
                    qr_refreshes,
                    can_pay_once,
                    shop: is_shop,
                    fallback_available,
                    fallback_loading: false,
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
        if let Some((order_id, bundle, params)) = launch_script {
            self.launch_order_script(generation, order_id, bundle, params);
        }
        terminal
    }
}

pub(crate) fn refreshes_qr(order: &OrderPayload, first_is_qr: bool, qr_refreshes: u8) -> bool {
    first_is_qr
        && order.status != PayOrderStatus::Granted
        && order.reason.as_deref() != Some("aborted")
        && qr_refreshes < QR_REFRESH_CAP
}
