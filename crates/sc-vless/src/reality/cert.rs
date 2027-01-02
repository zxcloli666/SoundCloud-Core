use crate::error::VlessError;

const OID_ED25519: &[u8] = &[0x06, 0x03, 0x2b, 0x65, 0x70];

pub fn build_reality_cert(ed25519_pub: &[u8; 32], hmac_sig: &[u8; 64], sni: &str) -> Vec<u8> {
    let version = der_tlv(0xa0, &der_tlv(0x02, &[0x02]));
    let serial = der_tlv(0x02, &[0x01]);
    let alg_id = der_tlv(0x30, OID_ED25519);
    let cn_val = if sni.is_empty() { "localhost" } else { sni };
    let cn = der_tlv(
        0x30,
        &der_tlv(
            0x31,
            &der_tlv(
                0x30,
                &[
                    &der_tlv(0x06, &[0x55, 0x04, 0x03])[..],
                    &der_tlv(0x0c, cn_val.as_bytes())[..],
                ]
                .concat(),
            ),
        ),
    );
    let validity = der_tlv(
        0x30,
        &[
            &der_tlv(0x17, b"260101000000Z")[..],
            &der_tlv(0x17, b"280101000000Z")[..],
        ]
        .concat(),
    );
    let mut spki_bits = Vec::with_capacity(33);
    spki_bits.push(0x00);
    spki_bits.extend_from_slice(ed25519_pub);
    let spki = der_tlv(0x30, &[&alg_id[..], &der_tlv(0x03, &spki_bits)[..]].concat());

    let tbs_inner = [
        &version[..],
        &serial[..],
        &alg_id[..],
        &cn[..],
        &validity[..],
        &cn[..],
        &spki[..],
    ]
    .concat();
    let tbs = der_tlv(0x30, &tbs_inner);

    let mut sig_bits = Vec::with_capacity(65);
    sig_bits.push(0x00);
    sig_bits.extend_from_slice(hmac_sig);
    let sig_val = der_tlv(0x03, &sig_bits);

    der_tlv(0x30, &[&tbs[..], &alg_id[..], &sig_val[..]].concat())
}

pub fn extract_cert_ed25519_and_sig(cert_der: &[u8]) -> Result<([u8; 32], [u8; 64]), VlessError> {
    let (tag, body, rest) = parse_der_tlv(cert_der)?;
    if tag != 0x30 || !rest.is_empty() {
        return Err(VlessError::RealityAuth("invalid x509 certificate".into()));
    }
    let (tbs_tag, tbs_body, rest) = parse_der_tlv(body)?;
    if tbs_tag != 0x30 {
        return Err(VlessError::RealityAuth("missing tbsCertificate".into()));
    }
    let (_alg_tag, _alg_body, rest) = parse_der_tlv(rest)?;
    let (sig_tag, sig_bits, _) = parse_der_tlv(rest)?;
    if sig_tag != 0x03 || sig_bits.len() != 65 || sig_bits[0] != 0x00 {
        return Err(VlessError::RealityAuth("invalid cert signature field".into()));
    }
    let sig: [u8; 64] = sig_bits[1..65]
        .try_into()
        .map_err(|_| VlessError::RealityAuth("invalid cert sig size".into()))?;

    let mut cur = tbs_body;
    let mut pub_key = None;
    while !cur.is_empty() {
        let (t, inner, next) = parse_der_tlv(cur)?;
        cur = next;
        if t == 0x30
            && let Ok((a_tag, a_body, spki_rest)) = parse_der_tlv(inner)
            && a_tag == 0x30
            && a_body == OID_ED25519
            && let Ok((b_tag, b_val, b_tail)) = parse_der_tlv(spki_rest)
            && b_tag == 0x03
            && b_tail.is_empty()
            && b_val.len() == 33
            && b_val[0] == 0x00
        {
            let pk: [u8; 32] = b_val[1..33]
                .try_into()
                .map_err(|_| VlessError::RealityAuth("bad ed25519 pubkey".into()))?;
            pub_key = Some(pk);
            break;
        }
    }
    let pk = pub_key.ok_or_else(|| {
        VlessError::RealityAuth("server cert is not an ed25519 reality cert".into())
    })?;
    Ok((pk, sig))
}

fn der_tlv(tag: u8, val: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + val.len());
    out.push(tag);
    if val.len() < 128 {
        out.push(val.len() as u8);
    } else if val.len() < 256 {
        out.push(0x81);
        out.push(val.len() as u8);
    } else {
        out.push(0x82);
        out.extend_from_slice(&(val.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(val);
    out
}

fn parse_der_tlv(buf: &[u8]) -> Result<(u8, &[u8], &[u8]), VlessError> {
    if buf.len() < 2 {
        return Err(VlessError::RealityAuth("truncated der".into()));
    }
    let tag = buf[0];
    let (len, hdr) = if (buf[1] & 0x80) == 0 {
        (buf[1] as usize, 2)
    } else {
        let count = (buf[1] & 0x7f) as usize;
        if count == 0 || count > 2 || buf.len() < 2 + count {
            return Err(VlessError::RealityAuth("invalid der length".into()));
        }
        let mut len = 0usize;
        for &b in &buf[2..2 + count] {
            len = (len << 8) | (b as usize);
        }
        (len, 2 + count)
    };
    if buf.len() < hdr + len {
        return Err(VlessError::RealityAuth("der value exceeds buffer".into()));
    }
    Ok((tag, &buf[hdr..hdr + len], &buf[hdr + len..]))
}
