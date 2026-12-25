use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use sc_auth::Auth;
use sc_net::{FetchRequest, Head, Net};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::watch;

use crate::error::ClientError;

const API_VERSION: u64 = 2;
const RUNNER_CAPS: &str = "runner=3; flows=open,qr,card_form,confirm,script";
const SCRIPT_CAPS: &str = "runner=3; flows=open,qr,script";
const PLAIN_CAPS: &str = "runner=0; flows=open,qr";
const FIRST_ID: u32 = 0x9000_0000;
pub(crate) const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub(crate) const POLL_TIMEOUT_MS: u64 = 15_000;

#[derive(Clone)]
pub struct PayClient {
    net: Net,
    token: watch::Receiver<Option<String>>,
    base: String,
    app_version: String,
    runner_supported: bool,
    script_supported: bool,
    pub(crate) device_id: Option<String>,
    source_pay: Option<String>,
    next_id: Arc<AtomicU32>,
}

impl PayClient {
    pub fn new(
        net: Net,
        auth: Auth,
        base: String,
        app_version: String,
        runner_supported: bool,
        script_supported: bool,
        device_id: Option<String>,
    ) -> Self {
        let base = base.trim_end_matches('/').to_string();
        let device_id = device_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        Self {
            net,
            token: auth.token(),
            base,
            app_version,
            runner_supported,
            script_supported,
            device_id,
            source_pay: None,
            next_id: Arc::new(AtomicU32::new(FIRST_ID)),
        }
    }

    pub fn with_source_pay(mut self, source_pay: Option<String>) -> Self {
        self.source_pay = source_pay
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        self
    }

    pub fn source_pay(&self) -> Option<&str> {
        self.source_pay.as_deref()
    }

    pub fn device_id(&self) -> Option<&str> {
        self.device_id.as_deref()
    }

    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        marked: bool,
        timeout_ms: u64,
    ) -> Result<T, ClientError> {
        self.request("GET", path, None, marked, timeout_ms).await
    }

    pub(crate) async fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        value: &Value,
        marked: bool,
        timeout_ms: u64,
    ) -> Result<T, ClientError> {
        let body = serde_json::to_vec(value).map_err(|_| ClientError::Decode)?;
        self.request("POST", path, Some(body), marked, timeout_ms)
            .await
    }

    pub(crate) async fn patch_json<T: DeserializeOwned>(
        &self,
        path: &str,
        value: &Value,
        marked: bool,
        timeout_ms: u64,
    ) -> Result<T, ClientError> {
        let body = serde_json::to_vec(value).map_err(|_| ClientError::Decode)?;
        self.request("PATCH", path, Some(body), marked, timeout_ms)
            .await
    }

    pub async fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        marked: bool,
        timeout_ms: u64,
    ) -> Result<T, ClientError> {
        let mut headers = vec![
            ("x-app-version".to_string(), self.app_version.clone()),
            (
                "x-pay-caps".to_string(),
                if self.runner_supported {
                    RUNNER_CAPS.to_string()
                } else if self.script_supported {
                    SCRIPT_CAPS.to_string()
                } else {
                    PLAIN_CAPS.to_string()
                },
            ),
        ];
        if let Some(source) = self.source_pay.as_deref() {
            headers.push(("x-pay-source".to_string(), source.to_string()));
        }
        if let Some(token) = self.token.borrow().clone() {
            headers.push(("x-session-id".to_string(), token));
        }
        if body.is_some() {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) | FIRST_ID;
        let url = format!("{}{path}", self.base);
        let response = self
            .net
            .fetch(FetchRequest {
                id,
                url,
                method: method.to_string(),
                headers,
                body: body.map(Into::into),
                timeout_ms: Some(timeout_ms),
                route: None,
                long_poll: false,
                trace: None,
            })
            .await;
        let clean = path.split('?').next().unwrap_or(path);
        let status = match response.head {
            Head::Answer { status, .. } => status,
            Head::Failed { error } => {
                tracing::warn!(method, path = clean, kind = ?error.kind, "[Pay] request failed");
                return Err(ClientError::Network(error.message));
            }
        };
        if !(200..300).contains(&status) {
            let code = serde_json::from_slice::<Value>(&response.body)
                .ok()
                .and_then(|val| val.get("message").and_then(Value::as_str).map(String::from));
            tracing::warn!(method, path = clean, status, code = ?code, "[Pay] request refused");
            return Err(ClientError::Status { status, code });
        }
        let parsed: Value =
            serde_json::from_slice(&response.body).map_err(|_| ClientError::Decode)?;
        if marked && parsed.get("api").and_then(Value::as_u64) != Some(API_VERSION) {
            tracing::warn!(method, path = clean, "[Pay] missing api 2 marker");
            return Err(ClientError::Shape);
        }
        serde_json::from_value(parsed).map_err(|_| ClientError::Decode)
    }
}
