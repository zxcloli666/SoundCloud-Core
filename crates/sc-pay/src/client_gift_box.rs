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
