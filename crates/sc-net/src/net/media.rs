use std::path::PathBuf;

use wreq::Response;
use wreq::header::HeaderMap;

use super::Net;
use crate::audio_route;
use crate::edge::Hop;
use crate::image_cache::{ImageResult, maintenance};
use crate::proxy::ProxyResult;

impl Net {
    pub async fn fetch_image(&self, target_url: &str) -> ImageResult {
        self.0.images.fetch_default(target_url).await
    }

    pub async fn fetch_image_via(&self, target_url: &str, upstreams: &[String]) -> ImageResult {
        self.0.images.fetch(target_url, upstreams).await
    }

    pub async fn fetch_image_encoded(&self, encoded: &str) -> ImageResult {
        self.0.images.handle(encoded).await
    }

    pub async fn fetch_asset(&self, target_url: &str, upstreams: &[String]) -> ProxyResult {
        self.0.proxy.fetch_target(target_url, upstreams).await
    }

    pub async fn fetch_asset_encoded(&self, encoded: &str) -> ProxyResult {
        self.0.proxy.fetch_encoded(encoded).await
    }

    pub async fn relayed_image(&self, target_url: &str, headers: &HeaderMap) -> (u16, Vec<u8>) {
        self.0.images.relayed(target_url, headers).await
    }

    pub async fn cache_size(&self) -> u64 {
        let dirs = self.cache_dirs();
        maintenance::cache_size(&dirs).await
    }

    pub async fn clear_cache(&self) -> Result<(), String> {
        let _guard = self.0.cache_lock.lock().await;
        let dirs = self.cache_dirs();
        maintenance::clear_cache(&dirs).await
    }

    pub async fn enforce_cache_limit(&self, limit_mb: u64) -> Result<u64, String> {
        if limit_mb == 0 {
            return Ok(0);
        }
        let _guard = self.0.cache_lock.lock().await;
        maintenance::enforce_limit(self.cache_dirs(), limit_mb).await
    }

    fn cache_dirs(&self) -> Vec<PathBuf> {
        vec![
            self.0.images.dir().to_path_buf(),
            self.0.proxy.assets_dir().to_path_buf(),
        ]
    }

    pub async fn audio_get_without_redirects(
        &self,
        url: &str,
        session_id: Option<&str>,
    ) -> Result<(Response, Hop), String> {
        audio_route::get_without_redirects(
            &self.0.media,
            &self.0.pro,
            &self.0.edge,
            &self.0.tracer,
            &self.0.relay_speed,
            url,
            session_id,
        )
        .await
    }

    pub async fn audio_get_in_order(
        &self,
        url: &str,
        session_id: Option<&str>,
    ) -> Result<(Response, Hop), String> {
        audio_route::get_in_order(
            &self.0.media,
            &self.0.pro,
            &self.0.edge,
            &self.0.tracer,
            &self.0.relay_speed,
            url,
            session_id,
        )
        .await
    }

    pub async fn audio_first_answer(
        &self,
        hops: &[Hop],
        session_id: Option<&str>,
    ) -> Result<(Response, usize), String> {
        audio_route::first_answer(
            &self.0.media,
            &self.0.pro,
            &self.0.edge,
            &self.0.tracer,
            &self.0.relay_speed,
            hops,
            session_id,
        )
        .await
    }
}
