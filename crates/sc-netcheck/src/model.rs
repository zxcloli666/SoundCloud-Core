use std::collections::BTreeMap;
use std::net::IpAddr;

use sc_net::{Fail, PathEvent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const REPORT_VERSION: u8 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct NetReport {
    pub version: u8,
    #[ts(type = "number")]
    pub at_ms: u64,
    pub trigger: Trigger,
    pub reason: Option<String>,
    pub duration_ms: u32,
    pub app: ReportAppInfo,
    pub verdict: Verdict,
    pub hint: Hint,
    pub remote: Remote,
    pub internet: Internet,
    pub targets: Vec<TargetCheck>,
    pub doh: Vec<DohProbe>,
    pub env: Option<EnvInfo>,
    #[serde(default)]
    pub probe_missing: bool,
    pub edge: EdgeSnapshot,
    pub recent: Vec<PathEvent>,
    #[serde(default)]
    #[ts(type = "string[]")]
    pub addrs: Vec<IpAddr>,
    #[serde(default)]
    pub volume: Option<VolumeProbe>,
    #[serde(default)]
    pub relay_volume: Vec<VolumeProbe>,
    #[serde(default)]
    pub pro_volume: Vec<VolumeProbe>,
    #[serde(default)]
    pub call: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Trigger {
    Manual,
    Auto,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ReportAppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub install: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Verdict {
    Checking,
    Ok,
    BackupDown,
    Partial,
    RelayOnly,
    Cut,
    Dns,
    DnsFailed,
    Reset,
    Timeout,
    Cert,
    Down,
    Offline,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Hint {
    None,
    Zapret,
    ZapretTimestamps,
    ZapretCut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Remote {
    Up,
    Down,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Internet {
    Online,
    Offline,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum TargetId {
    Relay,
    Pro,
    Images,
    Call,
    SoundCloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum Tone {
    Ok,
    Warn,
    Fail,
    Skip,
    Pending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum DnsState {
    Sane,
    Garbage,
    Spoofed,
    Failed,
    Unchecked,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct TargetCheck {
    pub id: TargetId,
    pub node: Option<String>,
    pub host: String,
    pub proxied: bool,
    pub system: DnsAnswer,
    pub doh: Option<DnsAnswer>,
    pub dns: DnsState,
    pub probe: Option<PhaseProbe>,
    pub doh_probe: Option<PhaseProbe>,
    pub app: Option<AppProbe>,
    pub ok: bool,
    pub cells: [Tone; 4],
    pub total_ms: Option<u32>,
    #[serde(default)]
    pub volume: Option<VolumeProbe>,
    #[serde(default)]
    pub route: Option<RelayRoute>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct RelayRoute {
    pub services: Vec<ServiceRoute>,
    pub upstreams: Vec<Upstream>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ServiceRoute {
    pub service: String,
    pub state: UpstreamState,
    pub probe: AppProbe,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct Upstream {
    pub origin: String,
    pub state: UpstreamState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum UpstreamState {
    Ok,
    Backup,
    Down,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct DnsAnswer {
    #[ts(type = "string[]")]
    pub addrs: Vec<IpAddr>,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
    pub provider: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct AppProbe {
    pub ok: bool,
    pub status: Option<u16>,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct DohProbe {
    pub provider: String,
    pub ok: bool,
    pub ms: Option<u32>,
    pub fail: Option<Fail>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EnvInfo {
    pub dpi: Vec<DpiTool>,
    pub services: Vec<ServiceInfo>,
    pub tcp_timestamps: Option<String>,
    pub zapret_config: Option<ZapretConfig>,
    pub units: Vec<String>,
    pub sandbox: Option<String>,
    pub proxy: bool,
    pub env_proxy: Vec<String>,
    pub vpn: Vec<String>,
    #[ts(type = "string[]")]
    pub dns_servers: Vec<IpAddr>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct DpiTool {
    pub name: String,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub image: Option<String>,
    pub strategy: Option<String>,
    pub start: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ZapretConfig {
    pub path: String,
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EdgeSnapshot {
    #[ts(type = "[string, number][]")]
    pub pins: Vec<(String, u64)>,
    pub pool: Vec<String>,
    #[serde(default)]
    pub pro: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct NetCheckState {
    pub running: bool,
    pub report: Option<NetReport>,
}

impl TargetId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relay => "relay",
            Self::Pro => "pro",
            Self::Images => "images",
            Self::Call => "call",
            Self::SoundCloud => "soundcloud",
        }
    }
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Ok => "ok",
            Self::BackupDown => "backup-down",
            Self::Partial => "partial",
            Self::RelayOnly => "relay-only",
            Self::Cut => "cut",
            Self::Dns => "dns",
            Self::DnsFailed => "dns-failed",
            Self::Reset => "reset",
            Self::Timeout => "timeout",
            Self::Cert => "cert",
            Self::Down => "down",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        }
    }
}

impl Hint {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Zapret => "zapret",
            Self::ZapretTimestamps => "zapret-timestamps",
            Self::ZapretCut => "zapret-cut",
        }
    }
}

impl Remote {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Unknown => "unknown",
        }
    }
}

impl Internet {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        }
    }
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
        }
    }
}

impl TargetCheck {
    pub fn pending(id: TargetId, node: Option<String>, host: String) -> Self {
        Self {
            id,
            node,
            host,
            proxied: false,
            system: DnsAnswer::default(),
            doh: None,
            dns: DnsState::Unchecked,
            probe: None,
            doh_probe: None,
            app: None,
            ok: false,
            cells: [Tone::Pending; 4],
            total_ms: None,
            volume: None,
            route: None,
        }
    }

    pub fn carries(&self, service: &str) -> bool {
        self.ok
            && self
                .route
                .as_ref()
                .is_some_and(|route| route.carries(service))
    }
}

impl PhaseProbe {
    pub fn passed(&self) -> bool {
        self.fail.is_none() && self.status.is_some_and(|status| status < 500)
    }
}

impl RelayRoute {
    pub fn carries(&self, service: &str) -> bool {
        self.services
            .iter()
            .any(|route| route.service == service && route.probe.ok)
    }

    pub fn carries_all(&self) -> bool {
        !self.services.is_empty() && self.services.iter().all(|route| route.probe.ok)
    }
}
