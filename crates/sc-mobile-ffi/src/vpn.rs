use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, mpsc};

use sc_net::sc_vless::VpnTier;
use sc_net::{
    Net, NetConfig, VpnAccountSnapshot, VpnKeyProvider, VpnStatus, VpnStorage,
};
use sha2::{Digest, Sha256};

use crate::error::MobileError;

static VPN_RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();

fn vpn_runtime() -> Result<&'static tokio::runtime::Runtime, MobileError> {
    VPN_RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("sc-mobile-vpn")
                .enable_all()
                .build()
                .map_err(|err| err.to_string())
        })
        .as_ref()
        .map_err(|reason| MobileError::Internal {
            reason: reason.clone(),
        })
}

fn block_on_vpn<F, T>(fut: F) -> Result<T, MobileError>
where
    F: Future<Output = Result<T, MobileError>> + Send + 'static,
    T: Send + 'static,
{
    let rt = vpn_runtime()?;
    if tokio::runtime::Handle::try_current().is_ok() {
        let (tx, rx) = mpsc::sync_channel(1);
        rt.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv().map_err(|_| MobileError::Internal {
            reason: "vpn runtime task dropped".into(),
        })?
    } else {
        rt.block_on(fut)
    }
}

#[uniffi::export(with_foreign)]
pub trait MobileVpnStorage: Send + Sync {
    fn read(&self) -> Result<Option<Vec<u8>>, MobileError>;
    fn write(&self, data: Vec<u8>) -> Result<(), MobileError>;
    fn clear(&self) -> Result<(), MobileError>;
}

#[uniffi::export(with_foreign)]
pub trait MobileVpnKeyProvider: Send + Sync {
    fn device_key(&self) -> Result<Vec<u8>, MobileError>;
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileVpnAccountSnapshot {
    pub user_id: String,
    pub session_id: String,
    pub is_star: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileVpnStatus {
    pub active: bool,
    pub has_config: bool,
    pub tier: Option<String>,
    pub bundle_version: Option<u64>,
    pub active_profile: Option<String>,
    pub active_server: Option<String>,
    pub server_count: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileVpnConfig {
    pub data_dir: String,
    pub cache_dir: String,
    pub app_version: String,
    pub verify_keys: Option<String>,
    pub config_url: Option<String>,
}

struct StorageAdapter(Arc<dyn MobileVpnStorage>);

impl VpnStorage for StorageAdapter {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        self.0
            .read()
            .map_err(|err| io::Error::other(err.to_string()))
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        self.0
            .write(data.to_vec())
            .map_err(|err| io::Error::other(err.to_string()))
    }

    fn clear(&self) -> io::Result<()> {
        self.0
            .clear()
            .map_err(|err| io::Error::other(err.to_string()))
    }
}

struct KeyProviderAdapter {
    inner: Arc<dyn MobileVpnKeyProvider>,
    fallback: [u8; 32],
}

impl VpnKeyProvider for KeyProviderAdapter {
    fn device_key(&self) -> [u8; 32] {
        match self.inner.device_key() {
            Ok(bytes) if bytes.len() == 32 => {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                key
            }
            Ok(bytes) if !bytes.is_empty() => Sha256::digest(&bytes).into(),
            _ => self.fallback,
        }
    }
}

#[derive(uniffi::Object)]
pub struct MobileVpnBridge {
    net: Net,
}

#[uniffi::export]
impl MobileVpnBridge {
    #[uniffi::constructor]
    pub fn new(
        config: MobileVpnConfig,
        storage: Option<Arc<dyn MobileVpnStorage>>,
        key_provider: Option<Arc<dyn MobileVpnKeyProvider>>,
    ) -> Result<Self, MobileError> {
        let data_dir = PathBuf::from(&config.data_dir);
        let cache_dir = PathBuf::from(&config.cache_dir);
        let mut net_cfg = NetConfig::new(&data_dir, &cache_dir);
        net_cfg.app_version = config.app_version;
        net_cfg.vpn_verify_keys = config.verify_keys;
        net_cfg.vpn_config_url = config.config_url;
        if let Some(storage) = storage {
            net_cfg.vpn_storage = Some(Arc::new(StorageAdapter(storage)));
        }
        if let Some(provider) = key_provider {
            let fallback = sc_net::FallbackFileKeyProvider::in_dir(&data_dir).device_key();
            net_cfg.vpn_key_provider = Some(Arc::new(KeyProviderAdapter {
                inner: provider,
                fallback,
            }));
        }
        let rt = vpn_runtime()?;
        let _guard = rt.enter();
        let net = Net::new(net_cfg).map_err(|err| MobileError::Internal {
            reason: err.to_string(),
        })?;
        Ok(Self { net })
    }

    pub fn on_account_change(
        &self,
        snapshot: Option<MobileVpnAccountSnapshot>,
    ) -> Result<MobileVpnStatus, MobileError> {
        let net = self.net.clone();
        let snap = snapshot.map(|s| VpnAccountSnapshot {
            user_id: s.user_id,
            session_id: s.session_id,
            is_star: s.is_star,
        });
        block_on_vpn(async move {
            let status = net
                .on_vpn_account_change(snap)
                .await
                .map_err(|reason| MobileError::Internal { reason })?;
            Ok(to_mobile_status(status))
        })
    }

    pub fn vpn_status(&self) -> MobileVpnStatus {
        to_mobile_status(self.net.vpn_status())
    }

    pub fn vpn_active(&self) -> bool {
        self.net.vpn_active()
    }
}

fn to_mobile_status(status: VpnStatus) -> MobileVpnStatus {
    MobileVpnStatus {
        active: status.active,
        has_config: status.has_config,
        tier: status.tier.map(|t| match t {
            VpnTier::Free => "free".to_string(),
            VpnTier::Star => "star".to_string(),
        }),
        bundle_version: status.bundle_version,
        active_profile: status.active_profile,
        active_server: status.active_server,
        server_count: u32::try_from(status.server_count).unwrap_or(u32::MAX),
    }
}
