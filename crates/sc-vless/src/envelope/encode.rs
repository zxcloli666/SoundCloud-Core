use crate::envelope::types::{VpnBundle, VpnProfileRecord, VpnServerRecord};
use crate::error::VlessError;
use crate::uri::{Fingerprint, Flow, Security, TransportConfig, VlessEndpoint, XhttpMode};

pub(crate) const BUNDLE_MAGIC: &[u8; 4] = b"SCVB";
pub(crate) const BUNDLE_VER: u8 = 1;
pub(crate) const MAX_STR_LEN: usize = 16 * 1024;
pub(crate) const MAX_LIST_LEN: usize = 1024;

pub fn encode_bundle(bundle: &VpnBundle) -> Result<Vec<u8>, VlessError> {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(BUNDLE_MAGIC);
    out.push(BUNDLE_VER);
    out.extend_from_slice(&bundle.version.to_be_bytes());
    out.extend_from_slice(&bundle.issued_at.to_be_bytes());
    out.extend_from_slice(&bundle.expires_at.to_be_bytes());
    out.push(bundle.tier as u8);
    put_count(&mut out, bundle.profiles.len())?;
    for profile in &bundle.profiles {
        encode_profile(&mut out, profile)?;
    }
    Ok(out)
}

fn encode_profile(out: &mut Vec<u8>, p: &VpnProfileRecord) -> Result<(), VlessError> {
    out.extend_from_slice(p.id.as_bytes());
    put_str(out, &p.name)?;
    out.push(p.tier as u8);
    out.extend_from_slice(&p.priority.to_be_bytes());
    put_count(out, p.servers.len())?;
    for server in &p.servers {
        encode_server(out, server)?;
    }
    Ok(())
}

fn encode_server(out: &mut Vec<u8>, s: &VpnServerRecord) -> Result<(), VlessError> {
    out.extend_from_slice(s.id.as_bytes());
    put_str(out, &s.name)?;
    out.extend_from_slice(&s.priority.to_be_bytes());
    put_count(out, s.tags.len())?;
    for tag in &s.tags {
        put_str(out, tag)?;
    }
    encode_endpoint(out, &s.endpoint)
}

fn encode_endpoint(out: &mut Vec<u8>, ep: &VlessEndpoint) -> Result<(), VlessError> {
    out.extend_from_slice(&ep.uuid);
    put_str(out, &ep.host)?;
    out.extend_from_slice(&ep.port.to_be_bytes());
    put_str(out, &ep.sni)?;
    out.push(match ep.flow {
        Flow::None => 0,
        Flow::XtlsRprxVision => 1,
    });
    encode_security(out, ep)?;
    encode_transport(out, &ep.transport)?;
    put_opt_str(out, ep.remark.as_deref())
}

fn encode_security(out: &mut Vec<u8>, ep: &VlessEndpoint) -> Result<(), VlessError> {
    match ep.security {
        Security::Reality => {
            out.push(1);
            let cfg = ep
                .reality
                .as_ref()
                .ok_or_else(|| VlessError::Envelope("missing reality config".into()))?;
            out.extend_from_slice(&cfg.public_key);
            put_bytes(out, &cfg.short_id)?;
            put_str(out, &cfg.spider_x)?;
            out.push(encode_fp(cfg.fingerprint));
        }
        Security::Tls => {
            out.push(2);
            let cfg = ep.tls.clone().unwrap_or_default();
            put_count(out, cfg.alpn.len())?;
            for proto in &cfg.alpn {
                put_str(out, proto)?;
            }
            match cfg.fingerprint {
                None => out.push(0),
                Some(fp) => {
                    out.push(1);
                    out.push(encode_fp(fp));
                }
            }
        }
    }
    Ok(())
}

fn encode_transport(out: &mut Vec<u8>, tr: &TransportConfig) -> Result<(), VlessError> {
    match tr {
        TransportConfig::Tcp => out.push(0),
        TransportConfig::Ws { path, host } => {
            out.push(1);
            put_str(out, path)?;
            put_opt_str(out, host.as_deref())?;
        }
        TransportConfig::HttpUpgrade { path, host } => {
            out.push(2);
            put_str(out, path)?;
            put_opt_str(out, host.as_deref())?;
        }
        TransportConfig::Xhttp {
            path,
            host,
            mode,
            extra,
        } => {
            out.push(3);
            put_str(out, path)?;
            put_opt_str(out, host.as_deref())?;
            out.push(match mode {
                XhttpMode::Auto => 0,
                XhttpMode::StreamOne => 1,
                XhttpMode::StreamUp => 2,
                XhttpMode::PacketUp => 3,
            });
            put_opt_str(out, extra.as_deref())?;
        }
    }
    Ok(())
}

fn encode_fp(fp: Fingerprint) -> u8 {
    match fp {
        Fingerprint::Chrome => 0,
        Fingerprint::Firefox => 1,
        Fingerprint::Safari => 2,
        Fingerprint::Random => 3,
    }
}

fn put_count(out: &mut Vec<u8>, len: usize) -> Result<(), VlessError> {
    if len > MAX_LIST_LEN {
        return Err(VlessError::Envelope("list exceeds limit".into()));
    }
    out.extend_from_slice(&(len as u16).to_be_bytes());
    Ok(())
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), VlessError> {
    if bytes.len() > MAX_STR_LEN {
        return Err(VlessError::Envelope("field exceeds limit".into()));
    }
    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn put_str(out: &mut Vec<u8>, s: &str) -> Result<(), VlessError> {
    put_bytes(out, s.as_bytes())
}

fn put_opt_str(out: &mut Vec<u8>, opt: Option<&str>) -> Result<(), VlessError> {
    match opt {
        None => {
            out.push(0);
            Ok(())
        }
        Some(s) => {
            out.push(1);
            put_str(out, s)
        }
    }
}
