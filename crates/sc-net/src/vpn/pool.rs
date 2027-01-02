use std::time::{Duration, Instant};

use sc_vless::{Security, TransportConfig, VlessEndpoint, VpnBundle, VpnTier};
use uuid::Uuid;

use super::types::{VpnServerMeta, VpnStatus};

const BASE_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub(crate) struct Candidate {
    pub id: Uuid,
    pub endpoint: VlessEndpoint,
    pub meta: VpnServerMeta,
}

struct ServerEntry {
    id: Uuid,
    profile_name: String,
    profile_priority: i32,
    server_name: String,
    server_priority: i32,
    order: usize,
    endpoint: VlessEndpoint,
    failures: u32,
    cooldown_until: Option<Instant>,
}

impl ServerEntry {
    fn meta(&self) -> VpnServerMeta {
        VpnServerMeta {
            profile_name: self.profile_name.clone(),
            server_name: self.server_name.clone(),
            transport: transport_label(&self.endpoint.transport).to_string(),
            security: security_label(self.endpoint.security).to_string(),
        }
    }

    fn to_candidate(&self) -> Candidate {
        Candidate {
            id: self.id,
            endpoint: self.endpoint.clone(),
            meta: self.meta(),
        }
    }

    fn in_cooldown(&self, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| now < until)
    }
}

#[derive(Default)]
pub(crate) struct ServerPool {
    tier: Option<VpnTier>,
    bundle_version: Option<u64>,
    entries: Vec<ServerEntry>,
    active_id: Option<Uuid>,
}

impl ServerPool {
    pub fn load_bundle(&mut self, bundle: VpnBundle) {
        let mut profiles = bundle.profiles;
        profiles.sort_by_key(|p| p.priority);
        let mut entries = Vec::new();
        let mut order = 0usize;
        for mut profile in profiles {
            profile.servers.sort_by_key(|s| s.priority);
            for server in profile.servers {
                entries.push(ServerEntry {
                    id: server.id,
                    profile_name: profile.name.clone(),
                    profile_priority: profile.priority,
                    server_name: server.name,
                    server_priority: server.priority,
                    order,
                    endpoint: server.endpoint,
                    failures: 0,
                    cooldown_until: None,
                });
                order += 1;
            }
        }
        entries.sort_by_key(|e| (e.profile_priority, e.server_priority, e.order));
        let keep_active = self
            .active_id
            .filter(|id| entries.iter().any(|e| e.id == *id));
        self.tier = Some(bundle.tier);
        self.bundle_version = Some(bundle.version);
        self.entries = entries;
        self.active_id = keep_active;
    }

    pub fn clear(&mut self) {
        self.tier = None;
        self.bundle_version = None;
        self.entries.clear();
        self.active_id = None;
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bundle_version(&self) -> Option<u64> {
        self.bundle_version
    }

    pub fn ordered_candidates(&self, now: Instant) -> Vec<Candidate> {
        if self.entries.is_empty() {
            return Vec::new();
        }
        let mut ready = Vec::new();
        let mut cooled = Vec::new();

        if let Some(active_id) = self.active_id
            && let Some(entry) = self.entries.iter().find(|e| e.id == active_id)
        {
            if entry.in_cooldown(now) {
                cooled.push(entry.to_candidate());
            } else {
                ready.push(entry.to_candidate());
            }
        }

        for entry in &self.entries {
            if Some(entry.id) == self.active_id {
                continue;
            }
            if entry.in_cooldown(now) {
                cooled.push(entry.to_candidate());
            } else {
                ready.push(entry.to_candidate());
            }
        }

        if ready.is_empty() {
            cooled
        } else {
            ready.extend(cooled);
            ready
        }
    }

    pub fn higher_priority_candidates(&self, now: Instant) -> Vec<Candidate> {
        let Some(active_id) = self.active_id else {
            return Vec::new();
        };
        let Some(active_pos) = self.entries.iter().position(|e| e.id == active_id) else {
            return Vec::new();
        };
        if active_pos == 0 {
            return Vec::new();
        }
        self.entries[..active_pos]
            .iter()
            .filter(|e| !e.in_cooldown(now))
            .map(ServerEntry::to_candidate)
            .collect()
    }

    pub fn mark_success(&mut self, id: Uuid) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.failures = 0;
            entry.cooldown_until = None;
            self.active_id = Some(id);
        }
    }

    pub fn mark_failure(&mut self, id: Uuid, now: Instant) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.failures = entry.failures.saturating_add(1);
            let shift = entry.failures.saturating_sub(1).min(6);
            let wait = BASE_BACKOFF
                .saturating_mul(1u32 << shift)
                .min(MAX_BACKOFF);
            entry.cooldown_until = Some(now + wait);
        }
        if self.active_id == Some(id) {
            self.active_id = None;
        }
    }

    pub fn active_meta(&self) -> Option<VpnServerMeta> {
        let entry = self
            .active_id
            .and_then(|id| self.entries.iter().find(|e| e.id == id))
            .or_else(|| self.entries.first())?;
        Some(entry.meta())
    }

    pub fn status(&self, active: bool) -> VpnStatus {
        let current = self
            .active_id
            .and_then(|id| self.entries.iter().find(|e| e.id == id));
        VpnStatus {
            active,
            has_config: !self.entries.is_empty(),
            tier: self.tier,
            bundle_version: self.bundle_version,
            active_profile: current.map(|e| e.profile_name.clone()),
            active_server: current.map(|e| e.server_name.clone()),
            server_count: self.entries.len(),
        }
    }
}

fn transport_label(transport: &TransportConfig) -> &'static str {
    match transport {
        TransportConfig::Tcp => "tcp",
        TransportConfig::Xhttp { .. } => "xhttp",
        TransportConfig::Ws { .. } => "ws",
        TransportConfig::HttpUpgrade { .. } => "httpupgrade",
    }
}

fn security_label(security: Security) -> &'static str {
    match security {
        Security::Reality => "reality",
        Security::Tls => "tls",
    }
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
