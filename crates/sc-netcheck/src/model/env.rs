use std::collections::BTreeMap;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DpiTool {
    pub name: String,
    pub args: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum ServiceState {
    Stopped,
    StartPending,
    StopPending,
    Running,
    ContinuePending,
    PausePending,
    Paused,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ServiceInfo {
    pub name: String,
    pub image: Option<String>,
    pub strategy: Option<String>,
    pub start: Option<u32>,
    #[serde(default)]
    pub state: Option<ServiceState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ZapretConfig {
    pub path: String,
    pub values: BTreeMap<String, String>,
}
