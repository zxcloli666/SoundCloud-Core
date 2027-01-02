use uuid::Uuid;

use crate::envelope::encode::{BUNDLE_MAGIC, BUNDLE_VER, MAX_LIST_LEN, MAX_STR_LEN};
use crate::envelope::types::{VpnBundle, VpnProfileRecord, VpnServerRecord, VpnTier};
use crate::error::VlessError;
use crate::uri::{
    Fingerprint, Flow, RealityConfig, Security, TlsConfig, TransportConfig, VlessEndpoint,
    XhttpMode,
};

pub fn decode_bundle(data: &[u8]) -> Result<VpnBundle, VlessError> {
    let mut r = Reader::new(data);
    if r.take(4)? != BUNDLE_MAGIC {
        return Err(VlessError::Envelope("bad bundle magic".into()));
    }
    if r.u8()? != BUNDLE_VER {
        return Err(VlessError::Envelope("unsupported bundle version".into()));
    }
    let version = r.u64()?;
    let issued_at = r.i64()?;
    let expires_at = r.i64()?;
    let tier = VpnTier::from_u8(r.u8()?)
        .ok_or_else(|| VlessError::Envelope("invalid bundle tier".into()))?;
    let profile_count = r.count()?;
    let mut profiles = Vec::with_capacity(profile_count);
    for _ in 0..profile_count {
        profiles.push(decode_profile(&mut r)?);
    }
    if !r.is_empty() {
        return Err(VlessError::Envelope("trailing bytes in bundle".into()));
    }
    Ok(VpnBundle {
        version,
        issued_at,
        expires_at,
        tier,
        profiles,
    })
}

fn decode_profile(r: &mut Reader<'_>) -> Result<VpnProfileRecord, VlessError> {
    let id = Uuid::from_bytes(r.array::<16>()?);
    let name = r.string()?;
    let tier = VpnTier::from_u8(r.u8()?)
        .ok_or_else(|| VlessError::Envelope("invalid profile tier".into()))?;
    let priority = r.i32()?;
    let server_count = r.count()?;
    let mut servers = Vec::with_capacity(server_count);
    for _ in 0..server_count {
        servers.push(decode_server(r)?);
    }
    Ok(VpnProfileRecord {
        id,
        name,
        tier,
        priority,
        servers,
    })
}

fn decode_server(r: &mut Reader<'_>) -> Result<VpnServerRecord, VlessError> {
    let id = Uuid::from_bytes(r.array::<16>()?);
    let name = r.string()?;
    let priority = r.i32()?;
    let tag_count = r.count()?;
    let mut tags = Vec::with_capacity(tag_count);
    for _ in 0..tag_count {
        tags.push(r.string()?);
    }
    let endpoint = decode_endpoint(r)?;
    Ok(VpnServerRecord {
        id,
        name,
        priority,
        tags,
        endpoint,
    })
}

fn decode_endpoint(r: &mut Reader<'_>) -> Result<VlessEndpoint, VlessError> {
    let uuid = r.array::<16>()?;
    let host = r.string()?;
    let port = r.u16()?;
    let sni = r.string()?;
    let flow = match r.u8()? {
        0 => Flow::None,
        1 => Flow::XtlsRprxVision,
        _ => return Err(VlessError::Envelope("invalid flow tag".into())),
    };
    let (security, reality, tls) = decode_security(r)?;
    let transport = decode_transport(r)?;
    let remark = r.opt_string()?;
    Ok(VlessEndpoint {
        uuid,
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

fn decode_security(
    r: &mut Reader<'_>,
) -> Result<(Security, Option<RealityConfig>, Option<TlsConfig>), VlessError> {
    match r.u8()? {
        1 => {
            let public_key = r.array::<32>()?;
            let short_id = r.bytes()?;
            let spider_x = r.string()?;
            let fingerprint = decode_fp(r.u8()?)?;
            Ok((
                Security::Reality,
                Some(RealityConfig {
                    public_key,
                    short_id,
                    spider_x,
                    fingerprint,
                }),
                None,
            ))
        }
        2 => {
            let alpn_len = r.count()?;
            let mut alpn = Vec::with_capacity(alpn_len);
            for _ in 0..alpn_len {
                alpn.push(r.string()?);
            }
            let fingerprint = match r.u8()? {
                0 => None,
                1 => Some(decode_fp(r.u8()?)?),
                _ => return Err(VlessError::Envelope("invalid tls fp flag".into())),
            };
            Ok((Security::Tls, None, Some(TlsConfig { alpn, fingerprint })))
        }
        _ => Err(VlessError::Envelope("invalid security tag".into())),
    }
}

fn decode_transport(r: &mut Reader<'_>) -> Result<TransportConfig, VlessError> {
    match r.u8()? {
        0 => Ok(TransportConfig::Tcp),
        1 => Ok(TransportConfig::Ws {
            path: r.string()?,
            host: r.opt_string()?,
        }),
        2 => Ok(TransportConfig::HttpUpgrade {
            path: r.string()?,
            host: r.opt_string()?,
        }),
        3 => Ok(TransportConfig::Xhttp {
            path: r.string()?,
            host: r.opt_string()?,
            mode: match r.u8()? {
                0 => XhttpMode::Auto,
                1 => XhttpMode::StreamOne,
                2 => XhttpMode::StreamUp,
                3 => XhttpMode::PacketUp,
                _ => return Err(VlessError::Envelope("invalid xhttp mode tag".into())),
            },
            extra: r.opt_string()?,
        }),
        _ => Err(VlessError::Envelope("invalid transport tag".into())),
    }
}

fn decode_fp(tag: u8) -> Result<Fingerprint, VlessError> {
    match tag {
        0 => Ok(Fingerprint::Chrome),
        1 => Ok(Fingerprint::Firefox),
        2 => Ok(Fingerprint::Safari),
        3 => Ok(Fingerprint::Random),
        _ => Err(VlessError::Envelope("invalid fingerprint tag".into())),
    }
}

struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }

    fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], VlessError> {
        if self.buf.len() < n {
            return Err(VlessError::Envelope("unexpected eof".into()));
        }
        let (head, tail) = self.buf.split_at(n);
        self.buf = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], VlessError> {
        self.take(N)?
            .try_into()
            .map_err(|_| VlessError::Envelope("slice conversion failed".into()))
    }

    fn u8(&mut self) -> Result<u8, VlessError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, VlessError> { Ok(u16::from_be_bytes(self.array::<2>()?)) }
    fn i32(&mut self) -> Result<i32, VlessError> { Ok(i32::from_be_bytes(self.array::<4>()?)) }
    fn u64(&mut self) -> Result<u64, VlessError> { Ok(u64::from_be_bytes(self.array::<8>()?)) }
    fn i64(&mut self) -> Result<i64, VlessError> { Ok(i64::from_be_bytes(self.array::<8>()?)) }

    fn count(&mut self) -> Result<usize, VlessError> {
        let n = self.u16()? as usize;
        if n > MAX_LIST_LEN {
            return Err(VlessError::Envelope("list exceeds limit".into()));
        }
        Ok(n)
    }

    fn bytes(&mut self) -> Result<Vec<u8>, VlessError> {
        let n = self.u16()? as usize;
        if n > MAX_STR_LEN {
            return Err(VlessError::Envelope("field exceeds limit".into()));
        }
        Ok(self.take(n)?.to_vec())
    }

    fn string(&mut self) -> Result<String, VlessError> {
        String::from_utf8(self.bytes()?)
            .map_err(|_| VlessError::Envelope("invalid utf-8 field".into()))
    }

    fn opt_string(&mut self) -> Result<Option<String>, VlessError> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.string()?)),
            _ => Err(VlessError::Envelope("invalid option flag".into())),
        }
    }
}
