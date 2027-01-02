use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};

use crate::error::VlessError;
use crate::uri::{
    Fingerprint, Flow, RealityConfig, Security, TlsConfig, TransportConfig, XhttpMode,
};

pub(crate) fn parse_security(query: &HashMap<String, String>) -> Result<Security, VlessError> {
    let sec = query
        .get("security")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match sec.as_str() {
        "reality" => Ok(Security::Reality),
        "tls" => Ok(Security::Tls),
        "" | "none" => Err(VlessError::InsecureNotAllowed("security=none")),
        other => Err(VlessError::InvalidUri(format!(
            "unsupported security: {other}"
        ))),
    }
}

pub(crate) fn parse_transport(
    query: &HashMap<String, String>,
) -> Result<TransportConfig, VlessError> {
    let kind = query
        .get("type")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match kind.as_str() {
        "" | "tcp" | "raw" => Ok(TransportConfig::Tcp),
        "ws" => Ok(TransportConfig::Ws {
            path: parse_path(query.get("path"))?,
            host: non_empty(query.get("host")),
        }),
        "httpupgrade" => Ok(TransportConfig::HttpUpgrade {
            path: parse_path(query.get("path"))?,
            host: non_empty(query.get("host")),
        }),
        "xhttp" | "splithttp" => Ok(TransportConfig::Xhttp {
            path: parse_path(query.get("path"))?,
            host: non_empty(query.get("host")),
            mode: parse_xhttp_mode(query.get("mode"))?,
            extra: non_empty(query.get("extra")),
        }),
        other => Err(VlessError::InvalidUri(format!(
            "unsupported transport: {other}"
        ))),
    }
}

pub(crate) fn parse_flow(
    query: &HashMap<String, String>,
    transport: &TransportConfig,
) -> Result<Flow, VlessError> {
    let Some(raw) = query.get("flow").map(|s| s.trim().to_ascii_lowercase()) else {
        return Ok(Flow::None);
    };
    let flow = match raw.as_str() {
        "" => Flow::None,
        "xtls-rprx-vision" | "xtls-rprx-vision-udp443" => Flow::XtlsRprxVision,
        other => {
            return Err(VlessError::InvalidUri(format!(
                "unsupported flow: {other}"
            )));
        }
    };
    if flow != Flow::None && !matches!(transport, TransportConfig::Tcp) {
        return Err(VlessError::InvalidUri(
            "xtls-rprx-vision requires tcp transport".into(),
        ));
    }
    Ok(flow)
}

pub(crate) fn parse_sni(
    query: &HashMap<String, String>,
    host: &str,
    security: Security,
) -> Result<String, VlessError> {
    let sni = non_empty(query.get("sni")).or_else(|| non_empty(query.get("servername")));
    match (security, sni) {
        (_, Some(s)) => Ok(s),
        (Security::Reality, None) => Err(VlessError::InvalidUri(
            "reality requires non-empty sni".into(),
        )),
        (Security::Tls, None) => Ok(host.to_owned()),
    }
}

pub(crate) fn parse_reality(query: &HashMap<String, String>) -> Result<RealityConfig, VlessError> {
    let raw_pbk = non_empty(query.get("pbk"))
        .ok_or_else(|| VlessError::InvalidUri("reality requires pbk".into()))?;
    let public_key = decode_pbk(&raw_pbk)?;
    if public_key.iter().all(|&b| b == 0) {
        return Err(VlessError::InvalidUri("pbk must not be all zeros".into()));
    }
    let short_id = parse_short_id(query.get("sid"))?;
    let spider_x = non_empty(query.get("spx")).unwrap_or_else(|| "/".to_owned());
    let fingerprint = match non_empty(query.get("fp")) {
        Some(fp) => parse_fingerprint(&fp)?,
        None => Fingerprint::Chrome,
    };
    Ok(RealityConfig {
        public_key,
        short_id,
        spider_x,
        fingerprint,
    })
}

pub(crate) fn parse_tls(query: &HashMap<String, String>) -> Result<TlsConfig, VlessError> {
    let alpn = non_empty(query.get("alpn"))
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let fingerprint = match non_empty(query.get("fp")) {
        Some(fp) => Some(parse_fingerprint(&fp)?),
        None => None,
    };
    Ok(TlsConfig { alpn, fingerprint })
}

fn parse_xhttp_mode(raw: Option<&String>) -> Result<XhttpMode, VlessError> {
    let Some(val) = raw.map(|s| s.trim().to_ascii_lowercase()) else {
        return Ok(XhttpMode::Auto);
    };
    match val.as_str() {
        "" | "auto" => Ok(XhttpMode::Auto),
        "stream-one" => Ok(XhttpMode::StreamOne),
        "stream-up" => Ok(XhttpMode::StreamUp),
        "packet-up" => Ok(XhttpMode::PacketUp),
        other => Err(VlessError::InvalidUri(format!(
            "unsupported xhttp mode: {other}"
        ))),
    }
}

fn parse_fingerprint(raw: &str) -> Result<Fingerprint, VlessError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chrome" | "edge" | "qq" | "360" => Ok(Fingerprint::Chrome),
        "firefox" => Ok(Fingerprint::Firefox),
        "safari" | "ios" | "macos" => Ok(Fingerprint::Safari),
        "random" | "randomized" => Ok(Fingerprint::Random),
        other => Err(VlessError::InvalidUri(format!(
            "unsupported fingerprint: {other}"
        ))),
    }
}

fn decode_pbk(raw: &str) -> Result<[u8; 32], VlessError> {
    let trimmed = raw.trim();
    let decoded = URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| STANDARD.decode(trimmed))
        .map_err(|_| VlessError::InvalidUri("invalid pbk base64".into()))?;
    decoded
        .try_into()
        .map_err(|_| VlessError::InvalidUri("pbk must decode to 32 bytes".into()))
}

fn parse_short_id(raw: Option<&String>) -> Result<Vec<u8>, VlessError> {
    let Some(s) = non_empty(raw) else {
        return Ok(Vec::new());
    };
    if s.len() > 16 || s.len() % 2 != 0 {
        return Err(VlessError::InvalidUri(
            "sid must be even-length hex up to 8 bytes".into(),
        ));
    }
    hex::decode(&s).map_err(|_| VlessError::InvalidUri("invalid sid hex".into()))
}

fn parse_path(raw: Option<&String>) -> Result<String, VlessError> {
    let path = non_empty(raw).unwrap_or_else(|| "/".to_owned());
    if !path.starts_with('/') {
        return Err(VlessError::InvalidUri("path must start with /".into()));
    }
    Ok(path)
}

fn non_empty(opt: Option<&String>) -> Option<String> {
    opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}
