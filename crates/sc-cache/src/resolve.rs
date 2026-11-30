use serde_json::Value;

use crate::cache::Cache;

impl Cache {
    pub async fn resolve_track(&self, url: &str) -> Option<Value> {
        for endpoint in self.bases.resolve_urls(url) {
            match self.net.audio_get_in_order(&endpoint, None).await {
                Ok((response, _)) if response.status().is_success() => {
                    match response.json::<Value>().await {
                        Ok(track) => return Some(track),
                        Err(error) => tracing::warn!("[resolve] {endpoint} decode: {error}"),
                    }
                }
                Ok((response, _)) => {
                    tracing::warn!("[resolve] {endpoint} answered {}", response.status());
                }
                Err(error) => tracing::warn!("[resolve] {endpoint} failed: {error}"),
            }
        }
        None
    }
}
