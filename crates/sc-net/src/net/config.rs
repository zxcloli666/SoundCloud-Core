use std::path::PathBuf;
use std::sync::Arc;

use rustls::RootCertStore;
use thiserror::Error;

use crate::image_cache::DEFAULT_UPSTREAM;
use crate::system_proxy::SystemProxy;
use crate::vpn::{VpnKeyProvider, VpnStorage};

#[derive(Debug, Error)]
pub enum NetError {
    #[error("failed to build http client: {0}")]
    Client(#[from] wreq::Error),
}

#[derive(Clone, Default)]
pub struct EdgeInit {
    pub relays: Vec<String>,
    pub calls: Vec<(String, f64)>,
    pub pros: Vec<String>,
}

#[derive(Clone)]
pub struct NetConfig {
    pub data_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub images_dir: PathBuf,
    pub images_upstream: String,
    pub client_prefix: String,
    pub user_agent: String,
    pub app_version: String,
    pub fingerprint: Option<String>,
    pub edge: EdgeInit,
    pub system_proxy: Option<Arc<dyn SystemProxy>>,
    pub dns_not_found_texts: Vec<String>,
    pub vpn_storage: Option<Arc<dyn VpnStorage>>,
    pub vpn_key_provider: Option<Arc<dyn VpnKeyProvider>>,
    pub vpn_verify_keys: Option<String>,
    pub vpn_config_url: Option<String>,
    pub vpn_allow_loopback: bool,
    pub vpn_custom_roots: Option<RootCertStore>,
}

impl NetConfig {
    pub fn new(data_dir: impl Into<PathBuf>, cache_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        let cache_dir = cache_dir.into();
        Self {
            images_dir: data_dir.join("images"),
            images_upstream: DEFAULT_UPSTREAM.to_string(),
            assets_dir: cache_dir.join("assets"),
            data_dir,
            client_prefix: "sc".to_string(),
            user_agent: "SoundCloudDesktop/0.0.0".to_string(),
            app_version: "0.0.0".to_string(),
            fingerprint: None,
            edge: EdgeInit::default(),
            system_proxy: None,
            dns_not_found_texts: Vec::new(),
            vpn_storage: None,
            vpn_key_provider: None,
            vpn_verify_keys: None,
            vpn_config_url: None,
            vpn_allow_loopback: false,
            vpn_custom_roots: None,
        }
    }
}
