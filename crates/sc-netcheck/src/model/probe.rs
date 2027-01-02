use std::net::IpAddr;

use sc_net::Fail;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct RelayRoute {
    pub services: Vec<ServiceRoute>,
    pub upstreams: Vec<Upstream>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ServiceRoute {
    pub service: String,
    pub state: UpstreamState,
    pub probe: AppProbe,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct Upstream {
    pub origin: String,
    pub state: UpstreamState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum UpstreamState {
    Ok,
    Backup,
    Down,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DnsAnswer {
    #[ts(type = "string[]")]
    pub addrs: Vec<IpAddr>,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
    pub provider: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct PhaseProbe {
    #[ts(type = "string | null")]
    pub addr: Option<IpAddr>,
    pub dns_ms: Option<u32>,
    pub tcp_ms: Option<u32>,
    pub tls_ms: Option<u32>,
    pub first_byte_ms: Option<u32>,
    pub status: Option<u16>,
    pub fail: Option<Fail>,
    pub cert_issuer: Option<String>,
    pub tcp_timestamps: Option<bool>,
    pub syn_retrans: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct AppProbe {
    pub ok: bool,
    pub status: Option<u16>,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VolumeProbe {
    #[serde(default)]
    pub host: String,
    pub shape: String,
    #[ts(type = "number")]
    pub bytes: u64,
    pub ms: u32,
    pub cut: bool,
    #[serde(default)]
    #[ts(type = "number")]
    pub speed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DohProbe {
    pub provider: String,
    pub ok: bool,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VpnProbeInfo {
    pub profile_name: String,
    pub server_name: String,
    pub transport: String,
    pub security: String,
}
