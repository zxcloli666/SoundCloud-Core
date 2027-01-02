use std::fmt;

use sc_vless::VpnTier;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq)]
pub struct VpnAccountSnapshot {
    pub user_id: String,
    pub session_id: String,
    pub is_star: bool,
}

impl fmt::Debug for VpnAccountSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VpnAccountSnapshot")
            .field("user_id", &self.user_id)
            .field("session_id", &"<redacted>")
            .field("is_star", &self.is_star)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct VpnStatus {
    pub active: bool,
    pub has_config: bool,
    pub tier: Option<VpnTier>,
    pub bundle_version: Option<u64>,
    pub active_profile: Option<String>,
    pub active_server: Option<String>,
    pub server_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnServerMeta {
    pub profile_name: String,
    pub server_name: String,
    pub transport: String,
    pub security: String,
}

#[derive(Clone, Debug)]
pub struct VpnProbeOutcome {
    pub server: VpnServerMeta,
    pub connect_ms: Option<u32>,
    pub tls_ms: Option<u32>,
    pub first_byte_ms: Option<u32>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct VpnForce;

#[derive(Clone, Copy, Debug)]
pub struct VpnBypass;

#[derive(Clone, Copy, Debug)]
pub(crate) struct VpnNoRedirect;
