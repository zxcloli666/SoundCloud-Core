use serde_json::Value;

use crate::client::{DEFAULT_TIMEOUT_MS, PayClient};
use crate::client_api::{encode_segment, with_device};
use crate::error::ClientError;
use crate::offer::OfferPayload;

impl PayClient {
    pub async fn offer(&self) -> Result<OfferPayload, ClientError> {
        let path = with_device("/api/me/offer", self.device_id.as_deref());
        self.get(&path, true, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn offer_shown(&self, id: &str) -> Result<OfferPayload, ClientError> {
        let path = with_device(
            &format!("/api/me/offer/{}/shown", encode_segment(id)),
            self.device_id.as_deref(),
        );
        self.request("POST", &path, None, true, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn offer_dismiss(&self, id: &str) -> Result<(), ClientError> {
        let path = format!("/api/me/offer/{}/dismiss", encode_segment(id));
        let _: Value = self
            .request("POST", &path, None, true, DEFAULT_TIMEOUT_MS)
            .await?;
        Ok(())
    }
}
