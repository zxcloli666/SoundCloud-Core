use std::sync::Arc;

use serde_json::json;

use crate::error::{PayOrderFailure, order_failure_of_reason};
use crate::format::{charge_amount, pass_serial};
use crate::state::{Pay, stop};
use crate::types::{PayOrderStatus, PayTierId};
use crate::views::{
    PayConfirmState, PayOrderActionView, PayOrderPhase, PayOrderSummary, PayOrderView,
};
use crate::window::PageVisit;
use crate::wire::OrderPayload;

impl Pay {
    pub(crate) fn launch_confirm_window(
        &self,
        generation: u64,
        url: String,
        bundle: sc_pay_card::Bundle,
    ) {
        stop(&mut self.lock().tasks.order_confirm);
        self.0.runner.abort();
        self.set_confirm_state(generation, &url, PayConfirmState::Opening);
        let weak = Arc::downgrade(&self.0);
        let runner = self.0.runner.clone();
        let env = self.card_env();
        let handle = self.0.runtime.spawn(async move {
            if weak.strong_count() == 0 {
                return;
            }
            let opened = runner.open(bundle, json!({}), env).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if opened.is_err() {
                pay.set_confirm_state(generation, &url, PayConfirmState::Failed);
                return;
            }
            pay.set_confirm_state(generation, &url, PayConfirmState::Open);
            drop(pay);
            let visit = runner.page(&url).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if pay.lock().tasks.order_gen != generation {
                return;
            }
            match visit {
                Ok(PageVisit::Aborted) => {}
                Ok(PageVisit::Refused | PageVisit::Failed) | Err(_) => {
                    pay.set_confirm_state(generation, &url, PayConfirmState::Failed);
                }
                Ok(PageVisit::Result(_) | PageVisit::Closed) => {
                    pay.set_confirm_state(generation, &url, PayConfirmState::Closed);
                }
            }
        });
        self.lock().tasks.order_confirm = Some(handle.abort_handle());
    }

    fn set_confirm_state(&self, generation: u64, url: &str, state: PayConfirmState) {
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation
                || st.tasks.confirm_opened_url.as_deref() != Some(url)
            {
                return;
            }
            if let Some(PayOrderActionView::Confirm { state: slot }) = &mut st.order.action {
                *slot = state;
            }
        }
        self.publish_order();
    }
}

pub(crate) fn order_summary(order: &OrderPayload) -> PayOrderSummary {
    PayOrderSummary {
        serial: pass_serial(&order.order_id),
        formatted_amount: charge_amount(order.amount_minor, order.currency),
        tier: PayTierId::parse(&order.tier),
        order_id: order.order_id.clone(),
        status: order.status,
        reason: order.reason.clone(),
        method: order.method,
        plan_id: order.plan_id.clone(),
        amount_minor: order.amount_minor,
        currency: order.currency,
        recurring: order.recurring,
        gift: order.gift,
        gift_code: order.gift_code.clone(),
        expires_at: order.expires_at,
        paid_at: order.paid_at,
        granted_at: order.granted_at,
        premium_until: order.premium_until,
        product_kind: order.product_kind,
        product_ref: order.product_ref.clone(),
        shop_result: order.shop_result.clone(),
        promo_discount_pct: order.promo_discount_pct,
        promo_bonus: order.promo_bonus.clone(),
    }
}

pub(crate) fn terminal_view(
    order: &OrderPayload,
    summary: PayOrderSummary,
    qr_refreshes: u8,
    can_pay_once: bool,
    shop: bool,
) -> PayOrderView {
    let (phase, failure, relink) = if order.status == PayOrderStatus::Granted {
        (PayOrderPhase::Granted, None, false)
    } else {
        let expired = (order.status == PayOrderStatus::Expired).then_some("expired");
        let failure = order_failure_of_reason(order.reason.as_deref().or(expired));
        (
            PayOrderPhase::Failed,
            Some(failure),
            failure == PayOrderFailure::Relink,
        )
    };
    PayOrderView {
        phase,
        order: Some(summary),
        action: None,
        failure,
        relink,
        qr_refreshes,
        can_pay_once,
        shop,
        fallback_available: false,
        fallback_loading: false,
    }
}
