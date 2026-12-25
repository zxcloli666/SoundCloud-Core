use serde_json::{Map, Value, json};

use crate::client::{DEFAULT_TIMEOUT_MS, PayClient};
use crate::error::ClientError;
use crate::partner::PartnerBonusView;

impl PayClient {
    pub async fn partner_bonus(&self) -> Result<PartnerBonusView, ClientError> {
        self.get("/api/me/partner-bonus", false, DEFAULT_TIMEOUT_MS)
            .await
    }

    pub async fn partner_attach(
        &self,
        slug: &str,
        choice: Option<&str>,
        via: Option<&str>,
    ) -> Result<PartnerBonusView, ClientError> {
        let mut body = Map::new();
        body.insert("slug".to_string(), Value::String(slug.to_string()));
        if let Some(choice) = choice {
            body.insert("choice".to_string(), Value::String(choice.to_string()));
        }
        if let Some(via) = via {
            body.insert("via".to_string(), Value::String(via.to_string()));
        }
        self.post_json(
            "/api/partners/attach",
            &Value::Object(body),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }

    pub async fn partner_set_choice(&self, choice: &str) -> Result<PartnerBonusView, ClientError> {
        self.patch_json(
            "/api/me/partner-bonus",
            &json!({ "choice": choice }),
            false,
            DEFAULT_TIMEOUT_MS,
        )
        .await
    }
}
