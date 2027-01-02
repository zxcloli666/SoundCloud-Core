use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::error::VlessError;
use crate::reality::auth::{derive_auth_key, extract_cert_ed25519_and_sig, verify_cert_hmac};
use crate::reality::client_hello::build_client_hello;
use crate::reality::handshake_io::{
    extract_first_cert, hs_msg_len, parse_server_hello, verify_server_cert_verify,
};
use crate::reality::record::{Tls13RecordCipher, read_tls_record, write_encrypted_record};
use crate::reality::stream::RealityStream;
use crate::reality::tls13::{
    compute_finished, derive_app_secrets, derive_handshake_secrets, derive_traffic_keys,
    verify_finished, wrap_handshake_msg,
};
use crate::uri::Fingerprint;

#[derive(Clone)]
pub struct RealityClientConfig {
    pub sni: String,
    pub public_key: [u8; 32],
    pub short_id: Vec<u8>,
    pub fingerprint: Fingerprint,
    pub alpn: Vec<String>,
}

pub async fn connect_reality<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    cfg: &RealityClientConfig,
) -> Result<RealityStream<S>, VlessError> {
    let mut eph_bytes = [0u8; 32];
    getrandom::fill(&mut eph_bytes).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let eph_sk = StaticSecret::from(eph_bytes);
    eph_bytes.zeroize();
    let eph_pk = PublicKey::from(&eph_sk).to_bytes();

    let mut client_random = [0u8; 32];
    getrandom::fill(&mut client_random).map_err(|e| VlessError::Crypto(e.to_string()))?;

    let mut auth_shared = eph_sk
        .diffie_hellman(&PublicKey::from(cfg.public_key))
        .to_bytes();
    let salt20: [u8; 20] = client_random[..20]
        .try_into()
        .map_err(|_| VlessError::RealityAuth("bad random prefix".into()))?;
    let mut auth_key = derive_auth_key(&auth_shared, &salt20)?;
    auth_shared.zeroize();

    let unix_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let ch = build_client_hello(
        &cfg.sni,
        &cfg.alpn,
        cfg.fingerprint,
        &eph_pk,
        &client_random,
        &auth_key,
        &cfg.short_id,
        unix_ts,
    )?;

    stream.write_all(&ch.record).await?;
    stream.flush().await?;

    let mut transcript = Sha256::new();
    transcript.update(&ch.handshake);

    let (sh_hdr, sh_body) = read_tls_record(&mut stream).await?;
    if sh_hdr[0] != 0x16 {
        return Err(VlessError::RealityAuth("expected ServerHello record".into()));
    }
    let (suite, server_pk) = parse_server_hello(&sh_body)?;
    transcript.update(&sh_body);
    let ch_sh_hash: [u8; 32] = transcript.clone().finalize().into();

    let mut ecdhe = eph_sk
        .diffie_hellman(&PublicKey::from(server_pk))
        .to_bytes();
    let hs = derive_handshake_secrets(&ecdhe, &ch_sh_hash)?;
    ecdhe.zeroize();

    let mut server_hs_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&hs.server_hs_secret, suite)?)?;
    let mut client_hs_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&hs.client_hs_secret, suite)?)?;

    let mut hs_buf = Vec::new();
    let mut leaf_pub: Option<[u8; 32]> = None;
    let mut cert_verified = false;
    let mut server_finished_ok = false;

    while !server_finished_ok {
        while hs_buf.len() < 4 || hs_buf.len() < 4 + hs_msg_len(&hs_buf) {
            let (hdr, body) = read_tls_record(&mut stream).await?;
            if hdr[0] == 0x14 {
                continue;
            }
            if hdr[0] != 0x17 {
                return Err(VlessError::RealityAuth("expected encrypted handshake".into()));
            }
            let (ctype, plain) = server_hs_cipher.decrypt_record(&hdr, &body)?;
            if ctype != 0x16 {
                return Err(VlessError::RealityAuth("unexpected inner handshake type".into()));
            }
            hs_buf.extend_from_slice(&plain);
        }

        let total = 4 + hs_msg_len(&hs_buf);
        let msg: Vec<u8> = hs_buf.drain(..total).collect();
        let msg_type = msg[0];
        let payload = &msg[4..];
        match msg_type {
            0x08 => transcript.update(&msg),
            0x0b => {
                let cert_der = extract_first_cert(payload)?;
                let (ed_pk, hmac_sig) = extract_cert_ed25519_and_sig(cert_der)?;
                if !verify_cert_hmac(&auth_key, &ed_pk, &hmac_sig) {
                    auth_key.zeroize();
                    return Err(VlessError::RealityAuth(
                        "server cert failed reality hmac verification".into(),
                    ));
                }
                leaf_pub = Some(ed_pk);
                transcript.update(&msg);
            }
            0x0f => {
                let pk_bytes = leaf_pub.ok_or_else(|| {
                    VlessError::RealityAuth("CertificateVerify before Certificate".into())
                })?;
                let th: [u8; 32] = transcript.clone().finalize().into();
                verify_server_cert_verify(&pk_bytes, &th, payload)?;
                cert_verified = true;
                transcript.update(&msg);
            }
            0x14 => {
                if !cert_verified {
                    return Err(VlessError::RealityAuth(
                        "Finished before CertificateVerify".into(),
                    ));
                }
                let th: [u8; 32] = transcript.clone().finalize().into();
                if !verify_finished(&hs.server_hs_secret, &th, payload)? {
                    return Err(VlessError::RealityAuth("server Finished MAC mismatch".into()));
                }
                transcript.update(&msg);
                server_finished_ok = true;
            }
            _ => transcript.update(&msg),
        }
    }
    auth_key.zeroize();

    let sf_hash: [u8; 32] = transcript.finalize().into();
    let app = derive_app_secrets(&hs.handshake_secret, &sf_hash)?;
    let client_fin_mac = compute_finished(&hs.client_hs_secret, &sf_hash)?;
    let client_fin_msg = wrap_handshake_msg(0x14, &client_fin_mac);

    stream.write_all(&[0x14, 0x03, 0x03, 0x00, 0x01, 0x01]).await?;
    write_encrypted_record(&mut stream, &mut client_hs_cipher, 0x16, &client_fin_msg).await?;
    stream.flush().await?;

    let read_cipher = Tls13RecordCipher::new(&derive_traffic_keys(&app.server_app_secret, suite)?)?;
    let write_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&app.client_app_secret, suite)?)?;
    Ok(RealityStream::new(stream, read_cipher, write_cipher))
}
