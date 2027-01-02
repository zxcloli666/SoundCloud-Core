use std::sync::atomic::Ordering;

use sc_vless::{
    VpnBundle, hash_user_id, open_local_cache, parse_verify_keys, seal_local_cache,
};

use super::config_fetch::{ConfigFetchOutcome, fetch_config};
use super::manager::VpnManager;
use super::types::{VpnAccountSnapshot, VpnStatus};
use crate::edge::Edge;
use crate::pro::ProClient;

impl VpnManager {
    pub fn apply_bundle(&self, bundle: VpnBundle, user_id: Option<&str>) -> Result<(), String> {
        if let Some(uid) = user_id {
            let key = self.inner().key_provider.device_key();
            let user_hash = hash_user_id(uid);
            let sealed = seal_local_cache(&bundle, &key, &user_hash)
                .map_err(|err| format!("vpn cache seal failed: {err}"))?;
            self.inner()
                .storage
                .write(&sealed)
                .map_err(|err| format!("vpn cache write failed: {err}"))?;
        }
        let available = {
            let mut pool = self
                .inner()
                .pool
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            pool.load_bundle(bundle);
            !pool.is_empty()
        };
        self.inner().has_servers.store(available, Ordering::Release);
        if !available {
            self.inner().active.store(false, Ordering::Release);
            self.inner().conn_pool.clear();
            self.inner().edge.unpin_vpn("vpn bundle empty");
        }
        Ok(())
    }

    pub async fn on_account_change(
        &self,
        snapshot: Option<VpnAccountSnapshot>,
        client: &wreq::Client,
        edge: &Edge,
        pro: &ProClient,
    ) -> Result<VpnStatus, String> {
        let Some(snap) = snapshot else {
            self.clear_all(edge);
            return Ok(self.status());
        };

        let cached_version = self.hydrate_from_cache(&snap.user_id);
        {
            let mut acc = self
                .inner()
                .account
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            *acc = Some(snap.clone());
        }

        let Some(keys_csv) = self.inner().verify_keys.as_deref() else {
            return Ok(self.status());
        };
        let ring = parse_verify_keys(keys_csv)
            .map_err(|err| format!("vpn verify keys invalid: {err}"))?;

        match fetch_config(
            client,
            edge,
            pro,
            &self.inner().config_url,
            &snap,
            cached_version,
            &ring,
        )
        .await
        {
            Ok(ConfigFetchOutcome::NotModified) => Ok(self.status()),
            Ok(ConfigFetchOutcome::Updated(bundle)) => {
                self.apply_bundle(bundle, Some(&snap.user_id))?;
                Ok(self.status())
            }
            Err(err) => {
                if self.has_servers() {
                    tracing::warn!("[VPN] config refresh failed, keeping cached bundle: {err}");
                    Ok(self.status())
                } else {
                    Err(err)
                }
            }
        }
    }

    pub fn clear_all(&self, edge: &Edge) {
        {
            let mut acc = self
                .inner()
                .account
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            *acc = None;
        }
        {
            let mut pool = self
                .inner()
                .pool
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            pool.clear();
        }
        self.inner().has_servers.store(false, Ordering::Release);
        self.inner().active.store(false, Ordering::Release);
        self.inner().conn_pool.clear();
        let _ = self.inner().storage.clear();
        edge.unpin_vpn("vpn account cleared");
    }

    fn hydrate_from_cache(&self, user_id: &str) -> Option<u64> {
        let blob = match self.inner().storage.read() {
            Ok(Some(bytes)) => bytes,
            _ => return None,
        };
        let key = self.inner().key_provider.device_key();
        let user_hash = hash_user_id(user_id);
        let bundle = match open_local_cache(&blob, &key, &user_hash) {
            Ok(bundle) => bundle,
            Err(err) => {
                tracing::warn!("[VPN] ignoring unreadable local cache: {err}");
                return None;
            }
        };
        let version = bundle.version;
        let mut pool = self
            .inner()
            .pool
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        pool.load_bundle(bundle);
        let available = !pool.is_empty();
        self.inner().has_servers.store(available, Ordering::Release);
        pool.bundle_version().or(Some(version))
    }
}
