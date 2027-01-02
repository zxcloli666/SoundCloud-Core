use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http::{Request, Response};
use rustls::{ClientConfig, RootCertStore};
use sc_vless::{VlessDialer, VlessError, VlessStream};
use tokio::time::timeout;
use uuid::Uuid;
use wreq::Body;
use wreq_proto::body::Incoming;

use super::config_fetch::{DEFAULT_CONFIG_URL, resolve_verify_keys};
use super::http_pool::VpnConnPool;
use super::http_wire::{BoxError, build_tls_config, default_roots};
use super::pool::ServerPool;
use super::ports::{VpnKeyProvider, VpnStorage};
use super::probe::probe_active;
use super::types::{VpnAccountSnapshot, VpnProbeOutcome, VpnServerMeta, VpnStatus};
use crate::edge::Edge;

const HIGHER_PRIORITY_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct VpnInit {
    pub edge: Edge,
    pub storage: Arc<dyn VpnStorage>,
    pub key_provider: Arc<dyn VpnKeyProvider>,
    pub verify_keys: Option<String>,
    pub config_url: Option<String>,
    pub allow_loopback: bool,
    pub custom_roots: Option<RootCertStore>,
    pub active_flag: Arc<AtomicBool>,
    pub available_flag: Arc<AtomicBool>,
}

pub(super) struct ManagerInner {
    pub edge: Edge,
    pub active: Arc<AtomicBool>,
    pub has_servers: Arc<AtomicBool>,
    pub pool: Mutex<ServerPool>,
    pub dialer: VlessDialer,
    pub inner_tls: Arc<ClientConfig>,
    pub inner_tls_h1: Arc<ClientConfig>,
    pub storage: Arc<dyn VpnStorage>,
    pub key_provider: Arc<dyn VpnKeyProvider>,
    pub verify_keys: Option<String>,
    pub config_url: String,
    pub allow_loopback: bool,
    pub conn_pool: VpnConnPool,
    pub account: Mutex<Option<VpnAccountSnapshot>>,
}

#[derive(Clone)]
pub struct VpnManager(Arc<ManagerInner>);

impl VpnManager {
    pub(super) fn inner(&self) -> &ManagerInner {
        &self.0
    }

    pub(crate) fn new(init: VpnInit) -> Self {
        let roots = init.custom_roots.unwrap_or_else(default_roots);
        let dialer = VlessDialer::with_root_store(roots.clone());
        let inner_tls = build_tls_config(roots.clone(), vec![b"h2".to_vec(), b"http/1.1".to_vec()]);
        let inner_tls_h1 = build_tls_config(roots, vec![b"http/1.1".to_vec()]);
        let verify_keys = resolve_verify_keys(init.verify_keys.as_deref());
        let config_url = init
            .config_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_CONFIG_URL.to_string());

        Self(Arc::new(ManagerInner {
            edge: init.edge,
            active: init.active_flag,
            has_servers: init.available_flag,
            pool: Mutex::new(ServerPool::default()),
            dialer,
            inner_tls: Arc::new(inner_tls),
            inner_tls_h1: Arc::new(inner_tls_h1),
            storage: init.storage,
            key_provider: init.key_provider,
            verify_keys,
            config_url,
            allow_loopback: init.allow_loopback,
            conn_pool: VpnConnPool::default(),
            account: Mutex::new(None),
        }))
    }

    pub fn is_active(&self) -> bool {
        self.0.active.load(Ordering::Acquire)
    }

    pub fn has_servers(&self) -> bool {
        self.0.has_servers.load(Ordering::Acquire)
    }

    pub fn set_active(&self, active: bool) {
        let prev = self.0.active.swap(active, Ordering::AcqRel);
        if prev && !active {
            self.0.conn_pool.clear();
        }
    }

    pub(crate) fn allow_loopback(&self) -> bool {
        self.0.allow_loopback
    }

    pub(crate) fn inner_tls(&self) -> Arc<ClientConfig> {
        self.0.inner_tls.clone()
    }

    pub(crate) fn inner_tls_http1(&self) -> Arc<ClientConfig> {
        self.0.inner_tls_h1.clone()
    }

    pub fn status(&self) -> VpnStatus {
        let pool = self
            .0
            .pool
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        pool.status(self.is_active())
    }

    pub fn active_server_meta(&self) -> Option<VpnServerMeta> {
        self.0
            .pool
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .active_meta()
    }

    pub(crate) fn active_server_id(&self) -> Option<Uuid> {
        self.0
            .pool
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .ordered_candidates(Instant::now())
            .first()
            .map(|c| c.id)
    }

    pub async fn dial_with_failover(
        &self,
        target_host: &str,
        target_port: u16,
    ) -> Result<(VlessStream, Uuid, VpnServerMeta), VlessError> {
        let candidates = {
            let pool = self
                .0
                .pool
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            pool.ordered_candidates(Instant::now())
        };
        if candidates.is_empty() {
            return Err(VlessError::Transport("no vpn servers configured".into()));
        }
        let mut last_err = VlessError::Transport("all vpn servers failed".into());
        for candidate in candidates {
            match self
                .0
                .dialer
                .connect(&candidate.endpoint, target_host, target_port)
                .await
            {
                Ok(stream) => {
                    let mut pool = self
                        .0
                        .pool
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    pool.mark_success(candidate.id);
                    return Ok((stream, candidate.id, candidate.meta));
                }
                Err(err) => {
                    let mut pool = self
                        .0
                        .pool
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    pool.mark_failure(candidate.id, Instant::now());
                    last_err = err;
                }
            }
        }
        Err(last_err)
    }

    pub async fn probe_higher_priority(&self, probe_host: &str, probe_port: u16) -> bool {
        let candidates = {
            let pool = self
                .0
                .pool
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            pool.higher_priority_candidates(Instant::now())
        };
        for candidate in candidates {
            let dial = timeout(
                HIGHER_PRIORITY_PROBE_TIMEOUT,
                self.0
                    .dialer
                    .connect(&candidate.endpoint, probe_host, probe_port),
            )
            .await;
            match dial {
                Ok(Ok(_stream)) => {
                    let mut pool = self
                        .0
                        .pool
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    pool.mark_success(candidate.id);
                    return true;
                }
                _ => {
                    let mut pool = self
                        .0
                        .pool
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    pool.mark_failure(candidate.id, Instant::now());
                }
            }
        }
        false
    }

    pub(crate) async fn send_http(
        &self,
        req: Request<Body>,
    ) -> Result<Response<Incoming>, BoxError> {
        self.0.conn_pool.send(self, req).await
    }

    pub async fn probe_active(
        &self,
        host: &str,
        port: u16,
        path: &str,
        use_tls: bool,
    ) -> Option<VpnProbeOutcome> {
        if !self.is_active() || !self.has_servers() {
            return None;
        }
        probe_active(self, host, port, path, use_tls).await
    }
}
