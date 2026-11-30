use std::collections::BTreeMap;
use std::net::IpAddr;

use futures_util::future::BoxFuture;
use tokio::net::TcpStream;

use crate::model::{DpiTool, EnvInfo};
use crate::scrub::capped;

const DPI_TOOLS: [&str; 10] = [
    "winws",
    "winws2",
    "goodbyedpi",
    "nfqws",
    "nfqws2",
    "tpws",
    "dvtws",
    "ciadpi",
    "byedpi",
    "spoofdpi",
];
const VPN_PREFIXES: [&str; 8] = [
    "tun",
    "tap",
    "utun",
    "wg",
    "ppp",
    "wintun",
    "zt",
    "tailscale",
];
const VPN_WORDS: [&str; 11] = [
    "vpn",
    "wireguard",
    "clash",
    "sing",
    "meta",
    "nekoray",
    "hiddify",
    "outline",
    "amnezia",
    "proton",
    "warp",
];
const ZAPRET_KEYS: [&str; 10] = [
    "MODE_FILTER",
    "FWTYPE",
    "NFQWS_ENABLE",
    "NFQWS2_ENABLE",
    "TPWS_ENABLE",
    "NFQWS_OPT",
    "NFQWS2_OPT",
    "NFQWS_PORTS_TCP",
    "NFQWS2_PORTS_TCP",
    "DISABLE_IPV6",
];
const ENV_PROXIES: [&str; 6] = [
    "ALL_PROXY",
    "all_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
];
const MAX_DPI: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpStats {
    pub timestamps: bool,
    pub syn_retrans: Option<u8>,
}

pub trait NetProbe: Send + Sync {
    fn detect_env(&self) -> BoxFuture<'static, EnvInfo>;

    fn tcp_stats(&self, stream: &TcpStream) -> Option<TcpStats> {
        let _ = stream;
        None
    }
}

pub fn env_proxy_names() -> Vec<String> {
    ENV_PROXIES
        .iter()
        .filter(|name| std::env::var_os(name).is_some())
        .map(|name| (*name).to_string())
        .collect()
}

pub fn distinct(tools: Vec<DpiTool>) -> Vec<DpiTool> {
    let mut kept: Vec<DpiTool> = Vec::new();
    for tool in tools {
        if kept.len() < MAX_DPI && !kept.contains(&tool) {
            kept.push(tool);
        }
    }
    kept
}

pub fn tool_for(process_name: &str) -> Option<&'static str> {
    let lower = process_name.trim().to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    DPI_TOOLS.iter().copied().find(|tool| *tool == stem)
}

pub fn tool_at(path: &str) -> Option<&'static str> {
    tool_for(path.rsplit('/').next().unwrap_or(path))
}

pub fn vpn_like(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VPN_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
        || VPN_WORDS.iter().any(|word| lower.contains(word))
}

pub fn uses_ts_fooling(args: &str) -> bool {
    args.split_whitespace().any(|token| {
        let fooling = token
            .strip_prefix("--dpi-desync-fooling=")
            .is_some_and(|list| list.split(',').any(|item| item == "ts"));
        fooling || token.contains("tcp_ts")
    })
}

pub fn cmdline(raw: &[u8]) -> String {
    let joined = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ");
    capped(&joined)
}

pub fn parse_zapret_config(text: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, rest)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !ZAPRET_KEYS.contains(&key) {
            continue;
        }
        let rest = rest.trim();
        let value = match rest.strip_prefix('"') {
            Some(open) => {
                let mut body = open.to_string();
                while !body.contains('"') {
                    let Some(next) = lines.next() else { break };
                    body.push('\n');
                    body.push_str(next);
                }
                body.split('"').next().unwrap_or_default().to_string()
            }
            None => rest
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string(),
        };
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        found.insert(key.to_string(), capped(&value));
    }
    found
}

pub fn netsh_timestamps(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output);
    let line = text
        .lines()
        .find(|line| line.contains("1323") && line.contains(':'))?;
    let value = line.rsplit(':').next()?.trim().to_ascii_lowercase();
    match value.as_str() {
        "" => None,
        "enabled" | "disabled" => Some(value),
        other => Some(other.chars().take(32).collect()),
    }
}

pub fn parse_resolv_conf(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("nameserver"))
        .filter_map(|rest| rest.split_whitespace().next())
        .filter_map(|addr| addr.split('%').next()?.parse().ok())
        .collect()
}

pub fn hidepid(mounts: &str) -> bool {
    mounts.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let _source = fields.next();
        fields.next() == Some("/proc")
            && fields.next() == Some("proc")
            && fields
                .next()
                .is_some_and(|options| options.contains("hidepid"))
    })
}

pub fn sysctl_timestamps(value: &str) -> Option<String> {
    match value.trim() {
        "" => None,
        "0" => Some("disabled".to_string()),
        "1" | "2" => Some("enabled".to_string()),
        other => Some(other.chars().take(32).collect()),
    }
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
