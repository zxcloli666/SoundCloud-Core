use sc_net::trace;
use serde_json::Value;

use crate::cache::{Cache, CacheEvent};

impl Cache {
    pub async fn resolve_track(&self, url: &str) -> Option<Value> {
        let trace_id = trace::new_trace();
        let mut last: Option<(&'static str, String)> = None;
        for endpoint in self.bases.resolve_urls(url) {
            let reply = trace::within(
                trace_id.clone(),
                self.net.audio_get_in_order(&endpoint, None),
            )
            .await;
            match reply {
                Ok((response, _)) if response.status().is_success() => {
                    match response.json::<Value>().await {
                        Ok(track) => return Some(track),
                        Err(error) => {
                            tracing::warn!("[resolve] {endpoint} decode: {error}");
                            last = Some(("DecodeError", error.to_string()));
                        }
                    }
                }
                Ok((response, _)) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    tracing::warn!("[resolve] {endpoint} answered {status}");
                    last = Some(("ApiError", format!("API {}: {body}", status.as_u16())));
                }
                Err(error) => {
                    tracing::warn!("[resolve] {endpoint} failed: {error}");
                    last = Some(("NetError", error));
                }
            }
        }
        let (class, message) = last.unwrap_or(("NetError", "Streaming request failed".to_string()));
        self.emit(CacheEvent::RequestFailed {
            service: "stream".to_string(),
            path: "/resolve".to_string(),
            class: class.to_string(),
            message,
            trace: trace_id,
        });
        None
    }
}
