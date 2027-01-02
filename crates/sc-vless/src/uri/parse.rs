use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use url::Url;
use uuid::Uuid;

use crate::error::VlessError;
use crate::uri::parse_fields::{
    parse_flow, parse_reality, parse_security, parse_sni, parse_tls, parse_transport,
};
use crate::uri::{Security, VlessEndpoint};

pub(crate) fn parse_vless_uri(raw: &str) -> Result<VlessEndpoint, VlessError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("vless://") {
        return Err(VlessError::InvalidUri("scheme must be vless://".into()));
    }
    let url = Url::parse(trimmed).map_err(|e| VlessError::InvalidUri(e.to_string()))?;
    if url.password().is_some() {
        return Err(VlessError::InvalidUri("unexpected password in userinfo".into()));
    }
    let uuid = Uuid::parse_str(url.username())
        .map_err(|_| VlessError::InvalidUri("invalid uuid".into()))?;
    let host = extract_host(&url)?;
    let port = url.port().unwrap_or(443);
    if port == 0 {
        return Err(VlessError::InvalidUri("port must be non-zero".into()));
    }

    let query: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.into_owned()))
        .collect();

    check_encryption(&query)?;
    reject_insecure_flags(&query)?;

    let security = parse_security(&query)?;
    let transport = parse_transport(&query)?;
    let flow = parse_flow(&query, &transport)?;
    let sni = parse_sni(&query, &host, security)?;
    let (reality, tls) = match security {
        Security::Reality => (Some(parse_reality(&query)?), None),
        Security::Tls => (None, Some(parse_tls(&query)?)),
    };
    let remark = url
        .fragment()
        .map(|f| percent_decode_str(f).decode_utf8_lossy().into_owned())
        .filter(|s| !s.is_empty());

    Ok(VlessEndpoint {
        uuid: *uuid.as_bytes(),
        host,
        port,
        security,
        sni,
        flow,
        reality,
        tls,
        transport,
        remark,
    })
}

fn extract_host(url: &Url) -> Result<String, VlessError> {
    let raw_host = url
        .host_str()
        .ok_or_else(|| VlessError::InvalidUri("missing host".into()))?;
    let host = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host)
        .trim();
    if host.is_empty() {
        return Err(VlessError::InvalidUri("empty host".into()));
    }
    Ok(host.to_owned())
}

fn check_encryption(query: &HashMap<String, String>) -> Result<(), VlessError> {
    if let Some(enc) = query.get("encryption") {
        let lower = enc.trim().to_ascii_lowercase();
        if !lower.is_empty() && lower != "none" {
            return Err(VlessError::InvalidUri(format!(
                "unsupported encryption: {enc}"
            )));
        }
    }
    Ok(())
}

fn reject_insecure_flags(query: &HashMap<String, String>) -> Result<(), VlessError> {
    for key in ["allowinsecure", "insecure"] {
        if let Some(val) = query.get(key) {
            let lower = val.trim().to_ascii_lowercase();
            if matches!(lower.as_str(), "1" | "true" | "yes") {
                return Err(VlessError::InsecureNotAllowed("allowInsecure=1"));
            }
            if !matches!(lower.as_str(), "" | "0" | "false" | "no") {
                return Err(VlessError::InvalidUri(format!("invalid {key} value")));
            }
        }
    }
    Ok(())
}
