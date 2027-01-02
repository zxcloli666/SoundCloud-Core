use std::net::{Ipv4Addr, Ipv6Addr};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::VlessError;
use crate::uri::Flow;

pub const VLESS_VERSION: u8 = 0;
pub const CMD_TCP: u8 = 1;
const ADDR_IPV4: u8 = 1;
const ADDR_DOMAIN: u8 = 2;
const ADDR_IPV6: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetAddr {
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
    Domain(String),
}

impl TargetAddr {
    pub fn from_host(host: &str) -> Result<Self, VlessError> {
        let trimmed = host.trim();
        if trimmed.is_empty() {
            return Err(VlessError::InvalidWire("empty target host".into()));
        }
        if let Ok(v4) = trimmed.parse::<Ipv4Addr>() {
            return Ok(Self::Ipv4(v4));
        }
        if let Ok(v6) = trimmed.parse::<Ipv6Addr>() {
            return Ok(Self::Ipv6(v6));
        }
        if trimmed.len() > 255 {
            return Err(VlessError::InvalidWire("domain exceeds 255 bytes".into()));
        }
        Ok(Self::Domain(trimmed.to_owned()))
    }

    pub fn host_string(&self) -> String {
        match self {
            Self::Ipv4(ip) => ip.to_string(),
            Self::Ipv6(ip) => ip.to_string(),
            Self::Domain(d) => d.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VlessRequest {
    pub uuid: [u8; 16],
    pub flow: Flow,
    pub target: TargetAddr,
    pub port: u16,
}

pub fn encode_request(req: &VlessRequest) -> Result<Vec<u8>, VlessError> {
    let addons = encode_addons(req.flow);
    if addons.len() > 255 {
        return Err(VlessError::InvalidWire("addons overflow".into()));
    }
    let mut out = Vec::with_capacity(64 + addons.len());
    out.push(VLESS_VERSION);
    out.extend_from_slice(&req.uuid);
    out.push(addons.len() as u8);
    out.extend_from_slice(&addons);
    out.push(CMD_TCP);
    out.extend_from_slice(&req.port.to_be_bytes());
    match &req.target {
        TargetAddr::Ipv4(ip) => {
            out.push(ADDR_IPV4);
            out.extend_from_slice(&ip.octets());
        }
        TargetAddr::Domain(host) => {
            if host.is_empty() || host.len() > 255 {
                return Err(VlessError::InvalidWire("invalid domain length".into()));
            }
            out.push(ADDR_DOMAIN);
            out.push(host.len() as u8);
            out.extend_from_slice(host.as_bytes());
        }
        TargetAddr::Ipv6(ip) => {
            out.push(ADDR_IPV6);
            out.extend_from_slice(&ip.octets());
        }
    }
    Ok(out)
}

pub async fn write_request<W: AsyncWrite + Unpin>(
    writer: &mut W,
    req: &VlessRequest,
) -> Result<(), VlessError> {
    let buf = encode_request(req)?;
    writer.write_all(&buf).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_request<R: AsyncRead + Unpin>(reader: &mut R) -> Result<VlessRequest, VlessError> {
    let version = reader.read_u8().await?;
    if version != VLESS_VERSION {
        return Err(VlessError::InvalidWire(format!("unsupported vless version: {version}")));
    }
    let mut uuid = [0u8; 16];
    reader.read_exact(&mut uuid).await?;
    let addons_len = reader.read_u8().await? as usize;
    let mut addons = vec![0u8; addons_len];
    if addons_len > 0 {
        reader.read_exact(&mut addons).await?;
    }
    let flow = decode_addons(&addons)?;
    let cmd = reader.read_u8().await?;
    if cmd != CMD_TCP {
        return Err(VlessError::InvalidWire(format!("unsupported vless command: {cmd}")));
    }
    let port = reader.read_u16().await?;
    let addr_type = reader.read_u8().await?;
    let target = match addr_type {
        ADDR_IPV4 => {
            let mut octets = [0u8; 4];
            reader.read_exact(&mut octets).await?;
            TargetAddr::Ipv4(Ipv4Addr::from(octets))
        }
        ADDR_DOMAIN => {
            let len = reader.read_u8().await? as usize;
            if len == 0 {
                return Err(VlessError::InvalidWire("empty domain".into()));
            }
            let mut buf = vec![0u8; len];
            reader.read_exact(&mut buf).await?;
            let host = String::from_utf8(buf)
                .map_err(|_| VlessError::InvalidWire("non-utf8 domain".into()))?;
            TargetAddr::Domain(host)
        }
        ADDR_IPV6 => {
            let mut octets = [0u8; 16];
            reader.read_exact(&mut octets).await?;
            TargetAddr::Ipv6(Ipv6Addr::from(octets))
        }
        other => {
            return Err(VlessError::InvalidWire(format!(
                "unknown address type: {other}"
            )));
        }
    };
    Ok(VlessRequest {
        uuid,
        flow,
        target,
        port,
    })
}

pub fn encode_response() -> [u8; 2] {
    [VLESS_VERSION, 0]
}

pub async fn write_response<W: AsyncWrite + Unpin>(writer: &mut W) -> Result<(), VlessError> {
    writer.write_all(&encode_response()).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_response<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(), VlessError> {
    let version = reader.read_u8().await?;
    if version != VLESS_VERSION {
        return Err(VlessError::InvalidWire(format!(
            "unsupported response version: {version}"
        )));
    }
    let addons_len = reader.read_u8().await? as usize;
    if addons_len > 0 {
        let mut skip = vec![0u8; addons_len];
        reader.read_exact(&mut skip).await?;
    }
    Ok(())
}

fn encode_addons(flow: Flow) -> Vec<u8> {
    let Some(name) = flow.as_str() else {
        return Vec::new();
    };
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(2 + bytes.len());
    out.push(0x0a);
    out.push(bytes.len() as u8);
    out.extend_from_slice(bytes);
    out
}

fn decode_addons(mut buf: &[u8]) -> Result<Flow, VlessError> {
    let mut flow = Flow::None;
    while !buf.is_empty() {
        let (tag, rest) = read_varint(buf)?;
        buf = rest;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        match wire_type {
            2 => {
                let (len, rest) = read_varint(buf)?;
                let len = len as usize;
                if rest.len() < len {
                    return Err(VlessError::InvalidWire("truncated protobuf field".into()));
                }
                let (val, tail) = rest.split_at(len);
                buf = tail;
                if field_num == 1 {
                    let s = std::str::from_utf8(val)
                        .map_err(|_| VlessError::InvalidWire("non-utf8 flow".into()))?;
                    flow = match s {
                        "" => Flow::None,
                        "xtls-rprx-vision" | "xtls-rprx-vision-udp443" => Flow::XtlsRprxVision,
                        other => {
                            return Err(VlessError::InvalidWire(format!(
                                "unsupported flow addon: {other}"
                            )));
                        }
                    };
                }
            }
            0 => {
                let (_, rest) = read_varint(buf)?;
                buf = rest;
            }
            _ => {
                return Err(VlessError::InvalidWire(
                    "unsupported protobuf wire type".into(),
                ));
            }
        }
    }
    Ok(flow)
}

fn read_varint(buf: &[u8]) -> Result<(u64, &[u8]), VlessError> {
    let mut val = 0u64;
    let mut shift = 0u32;
    for (idx, &b) in buf.iter().enumerate() {
        if shift >= 64 {
            return Err(VlessError::InvalidWire("varint overflow".into()));
        }
        val |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok((val, &buf[idx + 1..]));
        }
        shift += 7;
    }
    Err(VlessError::InvalidWire("truncated varint".into()))
}
