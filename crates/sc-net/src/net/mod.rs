mod clients;
mod config;
mod fetch;
mod media;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use tokio::runtime::Handle;
use tokio::sync::broadcast;

pub use config::{EdgeInit, NetConfig, NetError};

use self::clients::{build_fetch_client, build_media_client};
use self::fetch::InflightMap;
use crate::attempt::AttemptRing;
use crate::dns::{self, Fallback, doh::DohClient};
use crate::edge::{Edge, EdgeConfig, Tier};
use crate::events::NetEvent;
use crate::fetch::IDLE_PER_HOST;
use crate::health::{self, HealthHandle, HealthParams};
use crate::image_cache::ImageCache;
use crate::pace::{Pace, PaceTracker};
use crate::pro::ProClient;
use crate::proxy::AssetProxy;
use crate::relay_speed::RelaySpeed;
use crate::system_proxy::SystemProxy;
use crate::trace::TraceState;
use crate::traced::Tracer;
use crate::vpn::{
    FallbackFileKeyProvider, FileVpnStorage, VpnAccountSnapshot, VpnInit, VpnKeyProvider,
    VpnLayer, VpnManager, VpnProbeOutcome, VpnServerMeta, VpnStatus, VpnStorage,
};

const EVENT_CAPACITY: usize = 64;

struct NetInner {
    data_dir: PathBuf,
    client_prefix: String,
    app_version: String,
    user_agent: String,
    fingerprint: Option<String>,
    edge: Edge,
    dns: Fallback,
    doh: DohClient,
    pace: PaceTracker,
    attempts: AttemptRing,
    trace: TraceState,
    tracer: Tracer,
    pro: ProClient,
    vpn: VpnManager,
    relay_speed: RelaySpeed,
    proxy: AssetProxy,
    images: ImageCache,
    events: broadcast::Sender<NetEvent>,
    system_proxy: Option<Arc<dyn SystemProxy>>,
    quick: wreq::Client,
    patient: wreq::Client,
    one_shot: wreq::Client,
    direct: wreq::Client,
    media: wreq::Client,
    health_delivery: wreq::Client,
    health_probe: wreq::Client,
    inflight: InflightMap,
    next_seq: AtomicU64,
    cache_lock: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct Net(Arc<NetInner>);

impl Net {
    pub fn new(config: NetConfig) -> Result<Self, NetError> {
        let _ = std::fs::create_dir_all(&config.data_dir);
        let _ = std::fs::create_dir_all(&config.assets_dir);
        let _ = std::fs::create_dir_all(&config.images_dir);

        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let edge = Edge::new(Some(config.data_dir.clone()), events.clone());
        if !config.edge.relays.is_empty() || !config.edge.calls.is_empty() {
            edge.set_pool(config.edge.relays, config.edge.calls);
        }
        if !config.edge.pros.is_empty() {
            edge.set_pros(config.edge.pros);
        }

        let doh = DohClient::new(config.fingerprint.clone());
        let dns = dns::build_with_doh(
            edge.clone(),
            Handle::try_current().ok(),
            doh.clone(),
            config.dns_not_found_texts,
        );
        edge.attach_direct_fail_hook(dns.suspect_hook());

        let pace = PaceTracker::new();
        let attempts = AttemptRing::new();
        let trace = TraceState::new();
        let tracer = Tracer::new(
            edge.clone(),
            attempts.clone(),
            trace.clone(),
            config.app_version.clone(),
        );

        let vpn_available = Arc::new(AtomicBool::new(false));
        let vpn_active = Arc::new(AtomicBool::new(false));
        edge.attach_vpn_flags(vpn_available.clone(), vpn_active.clone());

        let vpn_storage: Arc<dyn VpnStorage> = config
            .vpn_storage
            .unwrap_or_else(|| Arc::new(FileVpnStorage::in_dir(&config.data_dir)));
        let vpn_key_provider: Arc<dyn VpnKeyProvider> = config
            .vpn_key_provider
            .unwrap_or_else(|| Arc::new(FallbackFileKeyProvider::in_dir(&config.data_dir)));
        let vpn = VpnManager::new(VpnInit {
            edge: edge.clone(),
            storage: vpn_storage,
            key_provider: vpn_key_provider,
            verify_keys: config.vpn_verify_keys,
            config_url: config.vpn_config_url,
            allow_loopback: config.vpn_allow_loopback,
            custom_roots: config.vpn_custom_roots,
            active_flag: vpn_active,
            available_flag: vpn_available,
        });

        let fp = config.fingerprint.as_deref();
        let ua = config.user_agent.as_str();
        let proxy_ref = config.system_proxy.as_ref();
        let quick =
            build_fetch_client(fp, ua, Pace::Quick, IDLE_PER_HOST, &dns, proxy_ref, Some(&vpn))?;
        let patient = build_fetch_client(
            fp,
            ua,
            Pace::Patient,
            IDLE_PER_HOST,
            &dns,
            proxy_ref,
            Some(&vpn),
        )?;
        let one_shot = build_fetch_client(fp, ua, Pace::Patient, 0, &dns, proxy_ref, Some(&vpn))?;
        let direct = build_fetch_client(fp, ua, Pace::Patient, 0, &dns, proxy_ref, None)?;
        let media = build_media_client(fp, ua, &dns, proxy_ref, &vpn)?;
        let pro = ProClient::build(edge.clone(), &dns, proxy_ref, fp)?;
        let health_delivery = health::builder(&dns, ua)
            .layer(VpnLayer::new(vpn.clone(), Some(ua), true))
            .build()?;
        let health_probe = health::probe_builder(&dns, ua).build()?;
        let relay_speed = RelaySpeed::new(edge.clone(), Some(health_probe.clone()));
        let asset_proxy = AssetProxy::new(
            config.assets_dir,
            media.clone(),
            pro.clone(),
            edge.clone(),
            tracer.clone(),
        );
        let images = ImageCache::new(
            config.images_dir,
            media.clone(),
            pro.clone(),
            edge.clone(),
            tracer.clone(),
            config.images_upstream,
        );

        Ok(Self(Arc::new(NetInner {
            data_dir: config.data_dir,
            client_prefix: config.client_prefix,
            app_version: config.app_version,
            user_agent: config.user_agent,
            fingerprint: config.fingerprint,
            edge,
            dns,
            doh,
            pace,
            attempts,
            trace,
            tracer,
            pro,
            vpn,
            relay_speed,
            proxy: asset_proxy,
            images,
            events,
            system_proxy: config.system_proxy,
            quick,
            patient,
            one_shot,
            direct,
            media,
            health_delivery,
            health_probe,
            inflight: Arc::new(Mutex::new(HashMap::new())),
            next_seq: AtomicU64::new(1),
            cache_lock: tokio::sync::Mutex::new(()),
        })))
    }

    pub fn start_health(&self) -> HealthHandle {
        self.start_health_on(&Handle::current())
    }

    pub fn start_health_on(&self, runtime: &Handle) -> HealthHandle {
        health::start(
            HealthParams {
                data_dir: self.0.data_dir.clone(),
                client_prefix: self.0.client_prefix.clone(),
                app_version: self.0.app_version.clone(),
                user_agent: self.0.user_agent.clone(),
                edge: self.0.edge.clone(),
                dns: self.0.dns.clone(),
                pro: self.0.pro.clone(),
                vpn: Some(self.0.vpn.clone()),
                system_proxy: self.0.system_proxy.clone(),
                events: self.0.events.clone(),
                delivery_client: self.0.health_delivery.clone(),
                probe_client: self.0.health_probe.clone(),
            },
            runtime,
        )
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NetEvent> {
        self.0.events.subscribe()
    }

    pub fn request_auto_check(&self, reason: &str) {
        let _ = self.0.events.send(NetEvent::AutoCheckRequested {
            reason: reason.to_string(),
        });
    }

    pub fn edge_config(&self) -> EdgeConfig {
        self.0.edge.config()
    }

    pub fn edge_note(&self, origin: &str, tier: Tier, ok: bool) {
        self.0.edge.edge_note(origin, tier, ok);
    }

    pub fn edge(&self) -> &Edge {
        &self.0.edge
    }

    pub fn dns(&self) -> &Fallback {
        &self.0.dns
    }

    pub fn pro(&self) -> &ProClient {
        &self.0.pro
    }

    pub fn relay_speed(&self) -> &RelaySpeed {
        &self.0.relay_speed
    }

    pub fn tracer(&self) -> &Tracer {
        &self.0.tracer
    }

    pub fn attempts(&self) -> &AttemptRing {
        &self.0.attempts
    }

    pub fn trace_state(&self) -> &TraceState {
        &self.0.trace
    }

    pub fn images(&self) -> &ImageCache {
        &self.0.images
    }

    pub fn asset_proxy(&self) -> &AssetProxy {
        &self.0.proxy
    }

    pub fn client(&self) -> &wreq::Client {
        match self.0.pace.now() {
            Pace::Quick => &self.0.quick,
            Pace::Patient => &self.0.patient,
        }
    }

    pub fn direct_client(&self) -> &wreq::Client {
        &self.0.direct
    }

    pub fn probe_client(&self) -> &wreq::Client {
        &self.0.health_probe
    }

    pub fn media_client(&self) -> &wreq::Client {
        &self.0.media
    }

    pub fn doh(&self) -> &DohClient {
        &self.0.doh
    }

    pub fn system_proxy(&self) -> Option<&Arc<dyn SystemProxy>> {
        self.0.system_proxy.as_ref()
    }

    pub fn is_proxied(&self, url: &str) -> bool {
        self.0
            .system_proxy
            .as_ref()
            .is_some_and(|proxy| proxy.is_proxied(url))
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.0.data_dir
    }

    pub fn app_version(&self) -> &str {
        &self.0.app_version
    }

    pub fn fingerprint(&self) -> Option<&str> {
        self.0.fingerprint.as_deref()
    }

    pub fn vpn(&self) -> &VpnManager {
        &self.0.vpn
    }

    pub fn vpn_active(&self) -> bool {
        self.0.vpn.is_active()
    }

    pub fn vpn_status(&self) -> VpnStatus {
        self.0.vpn.status()
    }

    pub fn vpn_server_meta(&self) -> Option<VpnServerMeta> {
        self.0.vpn.active_server_meta()
    }

    pub async fn on_vpn_account_change(
        &self,
        snapshot: Option<VpnAccountSnapshot>,
    ) -> Result<VpnStatus, String> {
        self.0
            .vpn
            .on_account_change(snapshot, self.client(), &self.0.edge, &self.0.pro)
            .await
    }

    pub async fn dial_active_vpn(
        &self,
        host: &str,
        port: u16,
    ) -> Result<sc_vless::VlessStream, sc_vless::VlessError> {
        let (stream, _, _) = self.0.vpn.dial_with_failover(host, port).await?;
        Ok(stream)
    }

    pub async fn probe_active_vpn(
        &self,
        host: &str,
        port: u16,
        path: &str,
        use_tls: bool,
    ) -> Option<VpnProbeOutcome> {
        self.0.vpn.probe_active(host, port, path, use_tls).await
    }
}

#[cfg(test)]
#[path = "../net_tests.rs"]
mod tests;
