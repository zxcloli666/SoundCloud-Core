use crate::error::VlessError;

#[derive(Clone, Debug)]
pub struct ParsedClientHello {
    pub client_random: [u8; 32],
    pub session_id: [u8; 32],
    pub cipher_suites: Vec<u16>,
    pub sni: Option<String>,
    pub x25519_key_share: Option<[u8; 32]>,
    pub alpn: Vec<String>,
    pub zero_sid_handshake: Vec<u8>,
}

pub fn parse_client_hello(handshake: &[u8]) -> Result<ParsedClientHello, VlessError> {
    if handshake.len() < 42 || handshake[0] != 0x01 {
        return Err(VlessError::Tls("not a tls ClientHello".into()));
    }
    let hs_len =
        ((handshake[1] as usize) << 16) | ((handshake[2] as usize) << 8) | (handshake[3] as usize);
    if handshake.len() != 4 + hs_len {
        return Err(VlessError::Tls("truncated ClientHello".into()));
    }
    let mut pos = 6;
    let client_random: [u8; 32] = handshake[pos..pos + 32]
        .try_into()
        .map_err(|_| VlessError::Tls("bad client random".into()))?;
    pos += 32;

    let sid_len = handshake[pos] as usize;
    pos += 1;
    if sid_len != 32 || pos + sid_len > handshake.len() {
        return Err(VlessError::Tls("ClientHello missing 32-byte session_id".into()));
    }
    let sid_offset = pos;
    let session_id: [u8; 32] = handshake[pos..pos + 32]
        .try_into()
        .map_err(|_| VlessError::Tls("bad session_id".into()))?;
    pos += 32;

    let mut zero_sid_handshake = handshake.to_vec();
    zero_sid_handshake[sid_offset..sid_offset + 32].fill(0);

    if pos + 2 > handshake.len() {
        return Err(VlessError::Tls("missing cipher suites".into()));
    }
    let cs_len = u16::from_be_bytes([handshake[pos], handshake[pos + 1]]) as usize;
    pos += 2;
    if !cs_len.is_multiple_of(2) || pos + cs_len > handshake.len() {
        return Err(VlessError::Tls("invalid cipher suites len".into()));
    }
    let mut cipher_suites = Vec::with_capacity(cs_len / 2);
    for chunk in handshake[pos..pos + cs_len].as_chunks::<2>().0 {
        cipher_suites.push(u16::from_be_bytes(*chunk));
    }
    pos += cs_len;

    if pos >= handshake.len() {
        return Err(VlessError::Tls("missing compression methods".into()));
    }
    let comp_len = handshake[pos] as usize;
    pos += 1 + comp_len;
    if pos + 2 > handshake.len() {
        return Err(VlessError::Tls("missing extensions".into()));
    }
    let ext_len = u16::from_be_bytes([handshake[pos], handshake[pos + 1]]) as usize;
    pos += 2;
    if pos + ext_len > handshake.len() {
        return Err(VlessError::Tls("truncated extensions".into()));
    }

    let exts = parse_extensions(&handshake[pos..pos + ext_len])?;
    Ok(ParsedClientHello {
        client_random,
        session_id,
        cipher_suites,
        sni: exts.sni,
        x25519_key_share: exts.x25519_key_share,
        alpn: exts.alpn,
        zero_sid_handshake,
    })
}

struct ParsedExtensions {
    sni: Option<String>,
    x25519_key_share: Option<[u8; 32]>,
    alpn: Vec<String>,
}

fn parse_extensions(mut buf: &[u8]) -> Result<ParsedExtensions, VlessError> {
    let mut sni = None;
    let mut x25519 = None;
    let mut alpn = Vec::new();
    while buf.len() >= 4 {
        let ext_type = u16::from_be_bytes([buf[0], buf[1]]);
        let ext_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        if buf.len() < 4 + ext_len {
            return Err(VlessError::Tls("truncated extension".into()));
        }
        let val = &buf[4..4 + ext_len];
        buf = &buf[4 + ext_len..];
        match ext_type {
            0x0000 if val.len() >= 5 => {
                let name_len = u16::from_be_bytes([val[3], val[4]]) as usize;
                if val.len() >= 5 + name_len
                    && let Ok(name) = std::str::from_utf8(&val[5..5 + name_len])
                {
                    sni = Some(name.to_owned());
                }
            }
            0x0033 if val.len() >= 2 => {
                let mut ks = &val[2..];
                while ks.len() >= 4 {
                    let group = u16::from_be_bytes([ks[0], ks[1]]);
                    let klen = u16::from_be_bytes([ks[2], ks[3]]) as usize;
                    if ks.len() < 4 + klen {
                        break;
                    }
                    if group == 0x001d && klen == 32 {
                        x25519 = ks[4..36].try_into().ok();
                    }
                    ks = &ks[4 + klen..];
                }
            }
            0x0010 if val.len() >= 2 => {
                let mut list = &val[2..];
                while !list.is_empty() {
                    let plen = list[0] as usize;
                    if list.len() < 1 + plen {
                        break;
                    }
                    if let Ok(p) = std::str::from_utf8(&list[1..1 + plen]) {
                        alpn.push(p.to_owned());
                    }
                    list = &list[1 + plen..];
                }
            }
            _ => {}
        }
    }
    Ok(ParsedExtensions {
        sni,
        x25519_key_share: x25519,
        alpn,
    })
}
