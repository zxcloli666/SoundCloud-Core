use serde_json::{Value, json};

use crate::client::{DEFAULT_TIMEOUT_MS, POLL_TIMEOUT_MS, PayClient};
use crate::error::ClientError;
use crate::shared_types::{PayReferral, PaySharedMembership, PaySharedPreview};
use crate::types::{PayMethodId, PayTierId};
use crate::wire::{
    BindStartPayload, BindStepPayload, BindsPayload, CancelPayload, CheckoutBody, ContinueRequest,
    GiftsPayload, InvitePayload, OrderPayload, PlansPayload, RedeemPayload, RefCheckPayload,
    SharedOverviewPayload, SubscriptionPayload,
};

impl PayClient {
    pub async fn plans(&self) -> Result<PlansPayload, ClientError> {
        self.get("/api/plans", true, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn checkout(&self, body: &CheckoutBody) -> Result<OrderPayload, ClientError> {
        let bytes = serde_json::to_vec(body).map_err(|_| ClientError::Decode)?;
        self.request(
            "POST",
            "/api/checkout",
            Some(bytes),
            true,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn continue_subscription(
        &self,
        req: &ContinueRequest,
    ) -> Result<OrderPayload, ClientError> {
        let bytes = serde_json::to_vec(req).map_err(|_| ClientError::Decode)?;
        self.request(
            "POST",
            "/api/subscription/continue",
            Some(bytes),
            true,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn order(&self, id: &str) -> Result<OrderPayload, ClientError> {
        let path = format!("/api/orders/{}", encode_segment(id));
        self.get(&path, true, POLL_TIMEOUT_MS).await
    }

    pub async fn fallback_order(
        &self,
        id: &str,
        tried: &[String],
    ) -> Result<OrderPayload, ClientError> {
        let path = format!("/api/orders/{}/fallback", encode_segment(id));
        self.post_json(&path, &json!({ "tried": tried }), true, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn subscription(&self) -> Result<SubscriptionPayload, ClientError> {
        let path = with_device("/api/me/subscription", self.device_id.as_deref());
        self.get(&path, true, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn cancel(&self, method: PayMethodId) -> Result<CancelPayload, ClientError> {
        self.post_json(
            "/api/subscription/cancel",
            &json!({ "method": method }),
            true,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn binds(&self) -> Result<BindsPayload, ClientError> {
        let path = with_device("/api/binds", self.device_id.as_deref());
        self.get(&path, true, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn bind_start(
        &self,
        method: PayMethodId,
        trial: bool,
    ) -> Result<BindStartPayload, ClientError> {
        let payload = if trial {
            json!({ "method": method, "purpose": "trial", "device_id": self.device_id })
        } else {
            json!({ "method": method })
        };
        self.post_json("/api/binds/start", &payload, true, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn bind_step(&self, session_id: i64) -> Result<BindStepPayload, ClientError> {
        self.post_json(
            "/api/binds/step",
            &json!({ "session_id": session_id }),
            true,
            POLL_TIMEOUT_MS,
        )
        .await
    }

    pub async fn bind_token(
        &self,
        session_id: i64,
        token: &str,
    ) -> Result<BindStepPayload, ClientError> {
        let payload = json!({ "session_id": session_id, "token": token });
        self.post_json("/api/binds/token", &payload, true, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn bind_cancel(
        &self,
        session_id: i64,
        reason: Option<&str>,
    ) -> Result<BindsPayload, ClientError> {
        let payload = json!({ "session_id": session_id, "reason": reason });
        self.post_json("/api/binds/cancel", &payload, true, POLL_TIMEOUT_MS)
            .await
    }

    pub async fn bind_remove(&self, method: PayMethodId) -> Result<BindsPayload, ClientError> {
        self.post_json(
            "/api/binds/remove",
            &json!({ "method": method }),
            true,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn redeem(&self, code: &str) -> Result<RedeemPayload, ClientError> {
        self.post_json(
            "/api/redeem",
            &json!({ "code": code }),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn shared(&self) -> Result<SharedOverviewPayload, ClientError> {
        self.get("/api/shared", false, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn shared_preview(
        &self,
        tier: PayTierId,
        plan_id: &str,
    ) -> Result<PaySharedPreview, ClientError> {
        let tier = tier.as_shared_str().unwrap_or("duo");
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("tier", tier)
            .append_pair("plan_id", plan_id)
            .finish();
        self.get(
            &format!("/api/shared/preview?{query}"),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn shared_join(&self, code: &str) -> Result<PaySharedMembership, ClientError> {
        self.post_json(
            "/api/shared/join",
            &json!({ "code": code }),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn shared_leave(&self) -> Result<(), ClientError> {
        let _: Value = self
            .request("POST", "/api/shared/leave", None, false, DEFAULT_TIMEOUT_MS)
            .await?;
        Ok(())
    }

    pub async fn shared_remove(&self, member: &str) -> Result<(), ClientError> {
        let _: Value = self
            .post_json(
                "/api/shared/remove",
                &json!({ "member": member }),
                false,
                DEFAULT_TIMEOUT_MS,
            )
            .await?;
        Ok(())
    }

    pub async fn shared_regenerate_invite(&self) -> Result<InvitePayload, ClientError> {
        self.request(
            "POST",
            "/api/shared/invite",
            None,
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn gifts(&self) -> Result<GiftsPayload, ClientError> {
        self.get("/api/me/gifts", false, DEFAULT_TIMEOUT_MS).await
    }

    pub async fn referral(&self) -> Result<PayReferral, ClientError> {
        self.get("/api/me/referral", false, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn check_ref(&self, code: &str) -> Result<RefCheckPayload, ClientError> {
        self.post_json(
            "/api/referral/check",
            &json!({ "code": code }),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }
}

pub(crate) fn with_device(path: &str, device_id: Option<&str>) -> String {
    match device_id {
        Some(id) if !id.is_empty() => {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("device_id", id)
                .finish();
            format!("{path}?{query}")
        }
        _ => path.to_string(),
    }
}

pub(crate) fn encode_segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}
