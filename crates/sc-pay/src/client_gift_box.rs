use sc_pay_card::acceptable_page;

use crate::client::{DEFAULT_TIMEOUT_MS, POLL_TIMEOUT_MS, PayClient};
use crate::client_api::encode_segment;
use crate::error::ClientError;
use crate::format::qr_matrix;
use crate::gift_box_types::{
    GiftBoxCatalogPayload, GiftBoxCheckoutBody, GiftBoxClaimBody, GiftBoxClaimResult,
    GiftBoxInspectPayload, GiftBoxMineResponse, GiftBoxOrderView,
};
use crate::types::PayOrderStatus;
use crate::wire::{OrderActionPayload, OrderPayload};

fn status_str(status: PayOrderStatus) -> String {
    match status {
        PayOrderStatus::Pending => "pending",
        PayOrderStatus::Granted => "granted",
        PayOrderStatus::Failed => "failed",
        PayOrderStatus::Expired => "expired",
        PayOrderStatus::Refunded => "refunded",
        PayOrderStatus::Unknown => "unknown",
    }
    .to_string()
}

fn to_order_view(payload: OrderPayload) -> GiftBoxOrderView {
    let (action_type, pay_url, qr_mat) = match payload.action {
        Some(OrderActionPayload::Qr { qr, url }) => (Some("qr".to_string()), url, qr_matrix(&qr)),
        Some(OrderActionPayload::Open { url, .. }) => (Some("open".to_string()), Some(url), None),
        Some(OrderActionPayload::Confirm { url, .. }) => {
            (Some("confirm".to_string()), Some(url), None)
        }
        Some(OrderActionPayload::Run { params, .. }) => {
            let url = params
                .get("payment_url")
                .and_then(|v| v.as_str())
                .filter(|u| acceptable_page(u))
                .map(String::from);
            (url.as_ref().map(|_| "open".to_string()), url, None)
        }
        Some(OrderActionPayload::Wait) => (Some("wait".to_string()), None, None),
        _ => (None, None, None),
    };
    GiftBoxOrderView {
        order_id: payload.order_id,
        status: status_str(payload.status),
        reason: payload.reason,
        action_type,
        pay_url,
        qr_matrix: qr_mat,
        gift_box: payload.shop_result.and_then(|r| r.gift_box),
    }
}

impl PayClient {
    pub async fn gift_box_catalog(&self) -> Result<GiftBoxCatalogPayload, ClientError> {
        self.get("/api/gift-boxes/catalog", false, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn gift_box_checkout(
        &self,
        body: &GiftBoxCheckoutBody,
    ) -> Result<GiftBoxOrderView, ClientError> {
        let bytes = serde_json::to_vec(body).map_err(|_| ClientError::Decode)?;
        let raw: OrderPayload = self
            .request(
                "POST",
                "/api/gift-boxes/checkout",
                Some(bytes),
                false,
                DEFAULT_TIMEOUT_MS,
            )
            .await?;
        Ok(to_order_view(raw))
    }

    pub async fn gift_box_order(&self, id: &str) -> Result<GiftBoxOrderView, ClientError> {
        let path = format!("/api/orders/{}", encode_segment(id));
        let raw: OrderPayload = self.get(&path, false, POLL_TIMEOUT_MS).await?;
        Ok(to_order_view(raw))
    }

    pub async fn gift_box_mine(&self) -> Result<GiftBoxMineResponse, ClientError> {
        self.get("/api/me/gift-boxes", false, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn gift_box_inspect(
        &self,
        token: &str,
    ) -> Result<GiftBoxInspectPayload, ClientError> {
        let path = format!("/api/gift-boxes/inspect/{}", encode_segment(token));
        self.get(&path, false, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn gift_box_claim(
        &self,
        token: &str,
        body: &GiftBoxClaimBody,
    ) -> Result<GiftBoxClaimResult, ClientError> {
        let path = format!("/api/gift-boxes/{}/claim", encode_segment(token));
        let bytes = serde_json::to_vec(body).map_err(|_| ClientError::Decode)?;
        self.request("POST", &path, Some(bytes), false, DEFAULT_TIMEOUT_MS)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::to_order_view;
    use crate::wire::OrderPayload;
    use serde_json::json;

    #[test]
    fn gift_box_run_action_extracts_payment_url() {
        let payload: OrderPayload = serde_json::from_value(json!({
            "order_id": "gb-1",
            "status": "pending",
            "reason": null,
            "method": "sbp",
            "plan_id": "m1",
            "tier": "solo",
            "amount_minor": 29900,
            "currency": "RUB",
            "recurring": false,
            "gift": false,
            "gift_code": null,
            "paid_at": null,
            "granted_at": null,
            "premium_until": 0,
            "action": {
                "type": "run",
                "bundle": {
                    "contract": 3,
                    "serial": 1,
                    "not_after": 2000000000,
                    "kid": "k1",
                    "entry": "cispay_sbp",
                    "flow": "order",
                    "allowed_hosts": ["cispay.app"],
                    "page_hosts": ["cispay.app"],
                    "qr_hosts": ["qr.nspk.ru"],
                    "script": "return {}",
                    "sig": "sig"
                },
                "params": {
                    "tx_id": "tx-gb",
                    "payment_url": "https://cispay.app/pay/tx-gb"
                }
            }
        }))
        .unwrap();
        let view = to_order_view(payload);
        assert_eq!(view.action_type.as_deref(), Some("open"));
        assert_eq!(
            view.pay_url.as_deref(),
            Some("https://cispay.app/pay/tx-gb")
        );
    }
}
