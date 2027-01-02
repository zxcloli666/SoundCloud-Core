use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::VlessError;
use crate::reality::record::{Tls13RecordCipher, read_tls_record};
use crate::reality::tls13::{
    SUITE_AES_128_GCM_SHA256, SUITE_CHACHA20_POLY1305_SHA256, Tls13Suite, cert_verify_input,
    wrap_handshake_msg,
};

pub(crate) fn hs_msg_len(buf: &[u8]) -> usize {
    ((buf[1] as usize) << 16) | ((buf[2] as usize) << 8) | (buf[3] as usize)
}

pub(crate) fn parse_server_hello(body: &[u8]) -> Result<(Tls13Suite, [u8; 32]), VlessError> {
    if body.len() < 42 || body[0] != 0x02 {
        return Err(VlessError::RealityAuth("invalid ServerHello".into()));
    }
    let sid_len = body[38] as usize;
    let mut pos = 39 + sid_len;
    if pos + 5 > body.len() {
        return Err(VlessError::RealityAuth("truncated ServerHello".into()));
    }
    let suite_id = u16::from_be_bytes([body[pos], body[pos + 1]]);
    let suite = Tls13Suite::from_u16(suite_id)
        .ok_or_else(|| VlessError::RealityAuth(format!("unsupported suite {suite_id:#x}")))?;
    pos += 3;
    let ext_len = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2;
    if pos + ext_len > body.len() {
        return Err(VlessError::RealityAuth(
            "truncated ServerHello extensions".into(),
        ));
    }
    let mut exts = &body[pos..pos + ext_len];
    let mut key_share = None;
    let mut is_tls13 = false;
    while exts.len() >= 4 {
        let kind = u16::from_be_bytes([exts[0], exts[1]]);
        let len = u16::from_be_bytes([exts[2], exts[3]]) as usize;
        if exts.len() < 4 + len {
            break;
        }
        let val = &exts[4..4 + len];
        exts = &exts[4 + len..];
        if kind == 0x002b && val == [0x03, 0x04] {
            is_tls13 = true;
        }
        if kind == 0x0033 && val.len() == 36 && val[0..4] == [0x00, 0x1d, 0x00, 0x20] {
            key_share = val[4..36].try_into().ok();
        }
    }
    if !is_tls13 {
        return Err(VlessError::RealityAuth(
            "server did not negotiate TLS 1.3".into(),
        ));
    }
    let pk = key_share
        .ok_or_else(|| VlessError::RealityAuth("missing server x25519 key_share".into()))?;
    Ok((suite, pk))
}

pub(crate) fn extract_first_cert(payload: &[u8]) -> Result<&[u8], VlessError> {
    if payload.len() < 7 {
        return Err(VlessError::RealityAuth(
            "truncated Certificate message".into(),
        ));
    }
    let ctx_len = payload[0] as usize;
    let pos = 1 + ctx_len + 3;
    if payload.len() < pos + 3 {
        return Err(VlessError::RealityAuth("missing leaf certificate".into()));
    }
    let cert_len = ((payload[pos] as usize) << 16)
        | ((payload[pos + 1] as usize) << 8)
        | (payload[pos + 2] as usize);
    if payload.len() < pos + 3 + cert_len {
        return Err(VlessError::RealityAuth("truncated leaf certificate".into()));
    }
    Ok(&payload[pos + 3..pos + 3 + cert_len])
}

pub(crate) fn verify_server_cert_verify(
    ed25519_pk: &[u8; 32],
    transcript_hash: &[u8; 32],
    payload: &[u8],
) -> Result<(), VlessError> {
    if payload.len() < 4 {
        return Err(VlessError::RealityAuth(
            "truncated CertificateVerify".into(),
        ));
    }
    let sig_scheme = u16::from_be_bytes([payload[0], payload[1]]);
    if sig_scheme != 0x0807 {
        return Err(VlessError::RealityAuth(
            "CertificateVerify not Ed25519".into(),
        ));
    }
    let sig_len = u16::from_be_bytes([payload[2], payload[3]]) as usize;
    if sig_len != 64 || payload.len() != 4 + sig_len {
        return Err(VlessError::RealityAuth("invalid Ed25519 sig len".into()));
    }
    let vk = VerifyingKey::from_bytes(ed25519_pk)
        .map_err(|_| VlessError::RealityAuth("invalid server ed25519 pubkey".into()))?;
    let sig = Signature::from_slice(&payload[4..])
        .map_err(|_| VlessError::RealityAuth("invalid ed25519 sig".into()))?;
    let input = cert_verify_input(transcript_hash);
    vk.verify(&input, &sig)
        .map_err(|_| VlessError::RealityAuth("CertificateVerify signature mismatch".into()))
}

pub(crate) fn choose_suite(suites: &[u16]) -> Tls13Suite {
    for &s in suites {
        if s == SUITE_AES_128_GCM_SHA256 {
            return Tls13Suite::Aes128GcmSha256;
        }
        if s == SUITE_CHACHA20_POLY1305_SHA256 {
            return Tls13Suite::ChaCha20Poly1305Sha256;
        }
    }
    Tls13Suite::Aes128GcmSha256
}

pub(crate) fn build_server_hello(
    server_random: &[u8; 32],
    session_id: &[u8; 32],
    suite: Tls13Suite,
    srv_x25519_pk: &[u8; 32],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(128);
    body.extend_from_slice(&[0x03, 0x03]);
    body.extend_from_slice(server_random);
    body.push(32);
    body.extend_from_slice(session_id);
    body.extend_from_slice(&suite.id().to_be_bytes());
    body.push(0x00);

    let mut exts = Vec::with_capacity(46);
    exts.extend_from_slice(&[0x00, 0x2b, 0x00, 0x02, 0x03, 0x04]);
    exts.extend_from_slice(&[0x00, 0x33, 0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
    exts.extend_from_slice(srv_x25519_pk);

    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);
    wrap_handshake_msg(0x02, &body)
}

pub(crate) fn build_cert_body(cert_der: &[u8]) -> Vec<u8> {
    let entry_len = 3 + cert_der.len() + 2;
    let mut out = Vec::with_capacity(1 + 3 + entry_len);
    out.push(0x00);
    out.push(((entry_len >> 16) & 0xff) as u8);
    out.push(((entry_len >> 8) & 0xff) as u8);
    out.push((entry_len & 0xff) as u8);
    out.push(((cert_der.len() >> 16) & 0xff) as u8);
    out.push(((cert_der.len() >> 8) & 0xff) as u8);
    out.push((cert_der.len() & 0xff) as u8);
    out.extend_from_slice(cert_der);
    out.extend_from_slice(&[0x00, 0x00]);
    out
}

pub(crate) async fn read_client_finished<S: AsyncRead + Unpin>(
    stream: &mut S,
    cipher: &mut Tls13RecordCipher,
) -> Result<Vec<u8>, VlessError> {
    loop {
        let (hdr, body) = read_tls_record(stream).await?;
        if hdr[0] == 0x14 {
            continue;
        }
        if hdr[0] != 0x17 {
            return Err(VlessError::RealityAuth(
                "expected client Finished record".into(),
            ));
        }
        let (ctype, plain) = cipher.decrypt_record(&hdr, &body)?;
        if ctype != 0x16 || plain.len() < 4 || plain[0] != 0x14 {
            return Err(VlessError::RealityAuth(
                "expected client Finished message".into(),
            ));
        }
        return Ok(plain[4..].to_vec());
    }
}

pub(crate) async fn forward_to_decoy<S: AsyncRead + AsyncWrite + Unpin>(
    mut client: S,
    initial_bytes: &[u8],
    dest: &str,
) -> Result<(), VlessError> {
    if dest.is_empty() {
        return Ok(());
    }
    let mut decoy = TcpStream::connect(dest).await?;
    decoy.write_all(initial_bytes).await?;
    decoy.flush().await?;
    let _ = tokio::io::copy_bidirectional(&mut client, &mut decoy).await;
    Ok(())
}
