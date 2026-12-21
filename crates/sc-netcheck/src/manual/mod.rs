mod detail;
mod volume;

pub use detail::cell_title;
pub use volume::{speed_text, volume_title, volume_tone};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::Verdict;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Os {
    Windows,
    Mac,
    Linux,
    Android,
    Ios,
}

impl Os {
    pub fn current() -> Self {
        Self::parse(std::env::consts::OS)
    }

    pub fn parse(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "windows" => Self::Windows,
            "macos" | "mac" | "darwin" => Self::Mac,
            "android" => Self::Android,
            "ios" => Self::Ios,
            _ => Self::Linux,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Column {
    Dns,
    Tcp,
    Tls,
    Http,
}

pub const COLUMNS: [Column; 4] = [Column::Dns, Column::Tcp, Column::Tls, Column::Http];

impl Column {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Dns => 0,
            Self::Tcp => 1,
            Self::Tls => 2,
            Self::Http => 3,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Dns => "netcheck.col_dns",
            Self::Tcp => "netcheck.col_tcp",
            Self::Tls => "netcheck.col_tls",
            Self::Http => "netcheck.col_http",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum ManualAction {
    Copy,
    Open,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ManualStep {
    pub text: String,
    pub action: ManualAction,
}

pub fn show_manual(verdict: Verdict) -> bool {
    matches!(
        verdict,
        Verdict::Dns
            | Verdict::DnsFailed
            | Verdict::Reset
            | Verdict::Timeout
            | Verdict::Cert
            | Verdict::Offline
            | Verdict::Unknown
    )
}

pub fn manual_steps(os: Os, host: &str) -> Vec<ManualStep> {
    let curl = if os == Os::Windows {
        "curl.exe"
    } else {
        "curl"
    };
    let url = format!("https://{host}/health");
    vec![
        ManualStep {
            text: format!("{curl} -v -m 15 {url}"),
            action: ManualAction::Copy,
        },
        ManualStep {
            text: format!("nslookup {host}; nslookup {host} 1.1.1.1"),
            action: ManualAction::Copy,
        },
        ManualStep {
            text: url,
            action: ManualAction::Open,
        },
    ]
}

pub fn fix_command(os: Os) -> Option<&'static str> {
    match os {
        Os::Windows => Some("netsh interface tcp set global timestamps=enabled"),
        Os::Linux => Some("sudo sysctl -w net.ipv4.tcp_timestamps=1"),
        Os::Mac | Os::Android | Os::Ios => None,
    }
}

#[cfg(test)]
mod tests;
