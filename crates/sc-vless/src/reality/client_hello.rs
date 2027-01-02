use crate::error::VlessError;
use crate::reality::auth::seal_session_id;
use crate::reality::tls13::wrap_handshake_msg;
use crate::uri::Fingerprint;

pub use crate::reality::ch_parse::{ParsedClientHello, parse_client_hello};

const GREASE_VALUES: [u16; 16] = [
    0x0a0a, 0x1a1a, 0x2a2a, 0x3a3a, 0x4a4a, 0x5a5a, 0x6a6a, 0x7a7a, 0x8a8a, 0x9a9a, 0xaaaa,
    0xbaba, 0xcaca, 0xdada, 0xeaea, 0xfafa,
];

pub struct BuiltClientHello {
    pub record: Vec<u8>,
    pub handshake: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub fn build_client_hello(
    sni: &str,
    alpn: &[String],
    fingerprint: Fingerprint,
    client_x25519_pk: &[u8; 32],
    client_random: &[u8; 32],
    auth_key: &[u8; 32],
    short_id: &[u8],
    unix_ts: u32,
) -> Result<BuiltClientHello, VlessError> {
    let profile = resolve_profile(fingerprint);
    let mut rnd = [0u8; 6];
    getrandom::fill(&mut rnd).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let grease = |idx: usize| GREASE_VALUES[(rnd[idx] as usize) & 0x0f];

    let mut body = Vec::with_capacity(512);
    body.extend_from_slice(&[0x03, 0x03]);
    body.extend_from_slice(client_random);
    body.push(32);
    let sid_body_offset = body.len();
    body.extend_from_slice(&[0u8; 32]);

    let suites = cipher_suites_for(profile, grease(0));
    put_u16(&mut body, (suites.len() * 2) as u16);
    for s in suites {
        put_u16(&mut body, s);
    }

    body.push(1);
    body.push(0);

    let exts = build_extensions(profile, sni, alpn, client_x25519_pk, &grease);
    put_u16(&mut body, exts.len() as u16);
    body.extend_from_slice(&exts);

    let mut handshake = wrap_handshake_msg(0x01, &body);
    let nonce12: [u8; 12] = client_random[20..32]
        .try_into()
        .map_err(|_| VlessError::RealityAuth("bad nonce".into()))?;
    let session_id = seal_session_id(auth_key, &nonce12, short_id, unix_ts, &handshake)?;

    let sid_hs_offset = 4 + sid_body_offset;
    handshake[sid_hs_offset..sid_hs_offset + 32].copy_from_slice(&session_id);

    let mut record = Vec::with_capacity(5 + handshake.len());
    record.extend_from_slice(&[0x16, 0x03, 0x01]);
    put_u16(&mut record, handshake.len() as u16);
    record.extend_from_slice(&handshake);

    Ok(BuiltClientHello { record, handshake })
}

fn resolve_profile(fp: Fingerprint) -> Fingerprint {
    if fp != Fingerprint::Random {
        return fp;
    }
    let mut b = [0u8; 1];
    let _ = getrandom::fill(&mut b);
    match b[0] % 3 {
        0 => Fingerprint::Chrome,
        1 => Fingerprint::Firefox,
        _ => Fingerprint::Safari,
    }
}

fn cipher_suites_for(fp: Fingerprint, grease: u16) -> Vec<u16> {
    match fp {
        Fingerprint::Chrome | Fingerprint::Random => vec![
            grease, 0x1301, 0x1302, 0x1303, 0xc02b, 0xc02f, 0xc02c, 0xc030, 0xcca9, 0xcca8, 0xc013,
            0xc014,
        ],
        Fingerprint::Firefox => vec![
            0x1301, 0x1303, 0x1302, 0xc02b, 0xc02f, 0xcca9, 0xcca8, 0xc02c, 0xc030, 0xc00a, 0xc009,
        ],
        Fingerprint::Safari => vec![
            grease, 0x1301, 0x1302, 0x1303, 0xc02c, 0xc02b, 0xcca9, 0xc030, 0xc02f, 0xcca8, 0xc00a,
        ],
    }
}

fn build_extensions(
    fp: Fingerprint,
    sni: &str,
    alpn: &[String],
    x25519_pk: &[u8; 32],
    grease: &impl Fn(usize) -> u16,
) -> Vec<u8> {
    let use_grease = fp != Fingerprint::Firefox;
    let mut exts = Vec::with_capacity(384);
    if use_grease {
        push_ext(&mut exts, grease(1), &[]);
    }
    if !sni.is_empty() {
        let mut sni_val = Vec::with_capacity(5 + sni.len());
        put_u16(&mut sni_val, (3 + sni.len()) as u16);
        sni_val.push(0x00);
        put_u16(&mut sni_val, sni.len() as u16);
        sni_val.extend_from_slice(sni.as_bytes());
        push_ext(&mut exts, 0x0000, &sni_val);
    }
    push_ext(&mut exts, 0x0017, &[]);
    push_ext(&mut exts, 0xff01, &[0x00]);

    let mut groups = Vec::new();
    if use_grease {
        put_u16(&mut groups, grease(2));
    }
    for g in [0x001du16, 0x0017, 0x0018] {
        put_u16(&mut groups, g);
    }
    let mut groups_ext = Vec::with_capacity(2 + groups.len());
    put_u16(&mut groups_ext, groups.len() as u16);
    groups_ext.extend_from_slice(&groups);
    push_ext(&mut exts, 0x000a, &groups_ext);

    push_ext(&mut exts, 0x000b, &[0x01, 0x00]);
    push_ext(&mut exts, 0x0023, &[]);

    let protos: Vec<&str> = if alpn.is_empty() {
        vec!["h2", "http/1.1"]
    } else {
        alpn.iter().map(String::as_str).collect()
    };
    let mut alpn_list = Vec::new();
    for p in protos {
        alpn_list.push(p.len() as u8);
        alpn_list.extend_from_slice(p.as_bytes());
    }
    let mut alpn_ext = Vec::with_capacity(2 + alpn_list.len());
    put_u16(&mut alpn_ext, alpn_list.len() as u16);
    alpn_ext.extend_from_slice(&alpn_list);
    push_ext(&mut exts, 0x0010, &alpn_ext);

    push_ext(&mut exts, 0x0005, &[0x01, 0x00, 0x00, 0x00, 0x00]);
    let sig_algs: &[u16] = &[0x0403, 0x0804, 0x0401, 0x0503, 0x0805, 0x0807, 0x0501, 0x0806];
    let mut sig_ext = Vec::with_capacity(2 + sig_algs.len() * 2);
    put_u16(&mut sig_ext, (sig_algs.len() * 2) as u16);
    for alg in sig_algs {
        put_u16(&mut sig_ext, *alg);
    }
    push_ext(&mut exts, 0x000d, &sig_ext);
    push_ext(&mut exts, 0x0012, &[]);

    let mut ks_entries = Vec::new();
    if use_grease {
        put_u16(&mut ks_entries, grease(2));
        put_u16(&mut ks_entries, 1);
        ks_entries.push(0x00);
    }
    put_u16(&mut ks_entries, 0x001d);
    put_u16(&mut ks_entries, 32);
    ks_entries.extend_from_slice(x25519_pk);
    let mut ks_ext = Vec::with_capacity(2 + ks_entries.len());
    put_u16(&mut ks_ext, ks_entries.len() as u16);
    ks_ext.extend_from_slice(&ks_entries);
    push_ext(&mut exts, 0x0033, &ks_ext);

    push_ext(&mut exts, 0x002d, &[0x01, 0x01]);
    let mut sv = Vec::new();
    if use_grease {
        put_u16(&mut sv, grease(3));
    }
    put_u16(&mut sv, 0x0304);
    put_u16(&mut sv, 0x0303);
    let mut sv_ext = Vec::with_capacity(1 + sv.len());
    sv_ext.push(sv.len() as u8);
    sv_ext.extend_from_slice(&sv);
    push_ext(&mut exts, 0x002b, &sv_ext);

    if use_grease {
        push_ext(&mut exts, grease(4), &[0x00]);
    }
    exts
}

fn push_ext(out: &mut Vec<u8>, kind: u16, data: &[u8]) {
    put_u16(out, kind);
    put_u16(out, data.len() as u16);
    out.extend_from_slice(data);
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}
