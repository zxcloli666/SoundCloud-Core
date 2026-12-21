use crate::client::{DEFAULT_TIMEOUT_MS, POLL_TIMEOUT_MS, PayClient};
use crate::client_api::encode_segment;
use crate::error::ClientError;
use crate::shop::{
    ShopCheckoutBody, ShopCustomTagSubmission, ShopOrderPayload, SubmitCustomTagBody,
    TagShopPayload,
};
use crate::wire::OrderPayload;

impl PayClient {
    pub async fn tag_shop(&self) -> Result<TagShopPayload, ClientError> {
        self.get("/api/shop/tags", false, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn shop_checkout(
        &self,
        body: &ShopCheckoutBody,
    ) -> Result<ShopOrderPayload, ClientError> {
        let bytes = serde_json::to_vec(body).map_err(|_| ClientError::Decode)?;
        self.request(
            "POST",
            "/api/shop/checkout",
            Some(bytes),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn shop_order(&self, id: &str) -> Result<ShopOrderPayload, ClientError> {
        let path = format!("/api/shop/orders/{}", encode_segment(id));
        self.get(&path, false, POLL_TIMEOUT_MS).await
    }

    pub async fn order_for(&self, is_shop: bool, id: &str) -> Result<OrderPayload, ClientError> {
        if is_shop {
            self.shop_order(id).await
        } else {
            self.order(id).await
        }
    }

    pub async fn submit_custom_tag(
        &self,
        id: &str,
        body: &SubmitCustomTagBody,
    ) -> Result<ShopCustomTagSubmission, ClientError> {
        let path = format!("/api/shop/custom-tag/{}/submit", encode_segment(id));
        let bytes = serde_json::to_vec(body).map_err(|_| ClientError::Decode)?;
        self.request("POST", &path, Some(bytes), false, DEFAULT_TIMEOUT_MS)
            .await
    }
}
