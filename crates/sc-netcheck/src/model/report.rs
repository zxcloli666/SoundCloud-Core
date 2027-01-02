use std::net::IpAddr;

use sc_net::PathEvent;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::env::EnvInfo;
use super::probe::{
    AppProbe, DnsAnswer, DohProbe, PhaseProbe, RelayRoute, VolumeProbe, VpnProbeInfo,
};

pub const REPORT_VERSION: u8 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Trigger {
    Manual,
    Auto,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ReportAppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub install: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Hint {
    None,
    Zapret,
    ZapretTimestamps,
    ZapretCut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Remote {
    Up,
    Down,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Internet {
    Online,
    Offline,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum TargetId {
    Relay,
    Pro,
    Images,
    Call,
    SoundCloud,
    Vpn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Tone {
    Ok,
    Warn,
    Fail,
    Skip,
    Pending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum DnsState {
    Sane,
    Garbage,
    Spoofed,
    Failed,
    Unchecked,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
    #[serde(default)]
    pub vpn: Option<VpnProbeInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct EdgeSnapshot {
    #[ts(type = "[string, number][]")]
    pub pins: Vec<(String, u64)>,
    pub pool: Vec<String>,
    #[serde(default)]
    pub pro: Vec<String>,
    #[serde(default)]
    pub vpn: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct NetCheckState {
    pub running: bool,
    pub report: Option<NetReport>,
}
