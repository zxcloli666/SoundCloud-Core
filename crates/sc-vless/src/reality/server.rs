use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::VlessError;
use crate::reality::auth::{
    build_reality_cert, compute_cert_hmac, derive_auth_key, open_session_id,
};
use crate::reality::client_hello::{ParsedClientHello, parse_client_hello};
use crate::reality::handshake_io::{
    build_cert_body, build_server_hello, choose_suite, forward_to_decoy, read_client_finished,
};
use crate::reality::record::{Tls13RecordCipher, write_encrypted_record};
use crate::reality::stream::RealityStream;
use crate::reality::tls13::{
    cert_verify_input, compute_finished, derive_app_secrets, derive_handshake_secrets,
    derive_traffic_keys, verify_finished, wrap_handshake_msg,
};

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct RealityServerConfig {
    pub private_key: [u8; 32],
    pub short_ids: Vec<Vec<u8>>,
    pub server_names: Vec<String>,
    #[zeroize(skip)]
    pub max_time_diff_secs: u64,
    pub dest: String,
}

pub enum RealityAcceptResult<S> {
    Authenticated(RealityStream<S>),
    DecoyForwarded,
}

pub async fn accept_reality<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    cfg: &RealityServerConfig,
) -> Result<RealityAcceptResult<S>, VlessError> {
    let mut raw_buf = Vec::with_capacity(1024);
    let mut hdr = [0u8; 5];
    if stream.read_exact(&mut hdr).await.is_err() {
        return Err(VlessError::RealityAuth("eof before ClientHello".into()));
    }
    raw_buf.extend_from_slice(&hdr);
    let rec_len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
    if hdr[0] != 0x16 || rec_len == 0 || rec_len > 16384 {
        forward_to_decoy(stream, &raw_buf, &cfg.dest).await?;
        return Ok(RealityAcceptResult::DecoyForwarded);
    }
    let mut body = vec![0u8; rec_len];
    if stream.read_exact(&mut body).await.is_err() {
        return Err(VlessError::RealityAuth("truncated ClientHello record".into()));
    }
    raw_buf.extend_from_slice(&body);

    let Some((parsed, mut auth_key)) = authenticate_client_hello(&body, cfg) else {
        forward_to_decoy(stream, &raw_buf, &cfg.dest).await?;
        return Ok(RealityAcceptResult::DecoyForwarded);
    };

    let client_pk = parsed
        .x25519_key_share
        .ok_or_else(|| VlessError::RealityAuth("missing client key_share".into()))?;
    let suite = choose_suite(&parsed.cipher_suites);

    let mut srv_eph_bytes = [0u8; 32];
    getrandom::fill(&mut srv_eph_bytes).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let srv_eph_sk = StaticSecret::from(srv_eph_bytes);
    srv_eph_bytes.zeroize();
    let srv_eph_pk = PublicKey::from(&srv_eph_sk).to_bytes();

    let mut server_random = [0u8; 32];
    getrandom::fill(&mut server_random).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let sh_msg = build_server_hello(&server_random, &parsed.session_id, suite, &srv_eph_pk);

    let mut transcript = Sha256::new();
    transcript.update(&body);
    transcript.update(&sh_msg);
    let ch_sh_hash: [u8; 32] = transcript.clone().finalize().into();

    let mut ecdhe = srv_eph_sk
        .diffie_hellman(&PublicKey::from(client_pk))
        .to_bytes();
    let hs = derive_handshake_secrets(&ecdhe, &ch_sh_hash)?;
    ecdhe.zeroize();

    let mut server_hs_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&hs.server_hs_secret, suite)?)?;
    let mut client_hs_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&hs.client_hs_secret, suite)?)?;

    let ee_msg = build_encrypted_extensions(parsed.alpn.first().map(String::as_str));
    transcript.update(&ee_msg);

    let mut ed_seed = [0u8; 32];
    getrandom::fill(&mut ed_seed).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let ed_sk = SigningKey::from_bytes(&ed_seed);
    ed_seed.zeroize();
    let ed_pk = ed_sk.verifying_key().to_bytes();

    let hmac_sig = compute_cert_hmac(&auth_key, &ed_pk);
    auth_key.zeroize();
    let cert_der = build_reality_cert(&ed_pk, &hmac_sig, parsed.sni.as_deref().unwrap_or(""));
    let cert_msg = wrap_handshake_msg(0x0b, &build_cert_body(&cert_der));
    transcript.update(&cert_msg);

    let cv_hash: [u8; 32] = transcript.clone().finalize().into();
    let cv_sig = ed_sk.sign(&cert_verify_input(&cv_hash)).to_bytes();
    let mut cv_body = Vec::with_capacity(68);
    cv_body.extend_from_slice(&[0x08, 0x07, 0x00, 0x40]);
    cv_body.extend_from_slice(&cv_sig);
    let cv_msg = wrap_handshake_msg(0x0f, &cv_body);
    transcript.update(&cv_msg);

    let fin_hash: [u8; 32] = transcript.clone().finalize().into();
    let srv_fin_mac = compute_finished(&hs.server_hs_secret, &fin_hash)?;
    let srv_fin_msg = wrap_handshake_msg(0x14, &srv_fin_mac);
    transcript.update(&srv_fin_msg);
    let sf_hash: [u8; 32] = transcript.finalize().into();

    let mut flight = Vec::with_capacity(11 + sh_msg.len());
    flight.extend_from_slice(&[0x16, 0x03, 0x03]);
    flight.extend_from_slice(&(sh_msg.len() as u16).to_be_bytes());
    flight.extend_from_slice(&sh_msg);
    flight.extend_from_slice(&[0x14, 0x03, 0x03, 0x00, 0x01, 0x01]);
    stream.write_all(&flight).await?;

    let mut hs_msgs =
        Vec::with_capacity(ee_msg.len() + cert_msg.len() + cv_msg.len() + srv_fin_msg.len());
    hs_msgs.extend_from_slice(&ee_msg);
    hs_msgs.extend_from_slice(&cert_msg);
    hs_msgs.extend_from_slice(&cv_msg);
    hs_msgs.extend_from_slice(&srv_fin_msg);
    write_encrypted_record(&mut stream, &mut server_hs_cipher, 0x16, &hs_msgs).await?;
    stream.flush().await?;

    let client_fin = read_client_finished(&mut stream, &mut client_hs_cipher).await?;
    if !verify_finished(&hs.client_hs_secret, &sf_hash, &client_fin)? {
        return Err(VlessError::RealityAuth("client Finished MAC mismatch".into()));
    }

    let app = derive_app_secrets(&hs.handshake_secret, &sf_hash)?;
    let read_cipher = Tls13RecordCipher::new(&derive_traffic_keys(&app.client_app_secret, suite)?)?;
    let write_cipher =
        Tls13RecordCipher::new(&derive_traffic_keys(&app.server_app_secret, suite)?)?;
    Ok(RealityAcceptResult::Authenticated(RealityStream::new(
        stream,
        read_cipher,
        write_cipher,
    )))
}

fn build_encrypted_extensions(alpn: Option<&str>) -> Vec<u8> {
    let body = match alpn {
        Some(proto) => {
            let p = proto.as_bytes();
            let mut ext = Vec::with_capacity(7 + p.len());
            ext.extend_from_slice(&[0x00, 0x10]);
            ext.extend_from_slice(&((3 + p.len()) as u16).to_be_bytes());
            ext.extend_from_slice(&((1 + p.len()) as u16).to_be_bytes());
            ext.push(p.len() as u8);
            ext.extend_from_slice(p);
            let mut out = Vec::with_capacity(2 + ext.len());
            out.extend_from_slice(&(ext.len() as u16).to_be_bytes());
            out.extend_from_slice(&ext);
            out
        }
        None => vec![0x00, 0x00],
    };
    wrap_handshake_msg(0x08, &body)
}

fn authenticate_client_hello(
    ch_handshake: &[u8],
    cfg: &RealityServerConfig,
) -> Option<(ParsedClientHello, [u8; 32])> {
    let parsed = parse_client_hello(ch_handshake).ok()?;
    let client_pk = parsed.x25519_key_share?;
    if !cfg.server_names.is_empty() {
        let sni = parsed.sni.as_deref()?;
        if !cfg
            .server_names
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(sni))
        {
            return None;
        }
    }
    let server_sk = StaticSecret::from(cfg.private_key);
    let mut shared = server_sk
        .diffie_hellman(&PublicKey::from(client_pk))
        .to_bytes();
    let salt20: [u8; 20] = parsed.client_random[..20].try_into().ok()?;
    let nonce12: [u8; 12] = parsed.client_random[20..32].try_into().ok()?;
    let auth_key = derive_auth_key(&shared, &salt20).ok()?;
    shared.zeroize();

    let payload = open_session_id(
        &auth_key,
        &nonce12,
        &parsed.session_id,
        &parsed.zero_sid_handshake,
    )
    .ok()?;

    if cfg.max_time_diff_secs > 0 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        if now.abs_diff(payload.unix_ts as u64) > cfg.max_time_diff_secs {
            return None;
        }
    }
    if !short_id_allowed(&payload.short_id, &cfg.short_ids) {
        return None;
    }
    Some((parsed, auth_key))
}

fn short_id_allowed(received: &[u8; 8], allowed: &[Vec<u8>]) -> bool {
    if allowed.is_empty() {
        return bool::from(received.ct_eq(&[0u8; 8]));
    }
    allowed.iter().any(|sid| {
        let mut padded = [0u8; 8];
        let n = sid.len().min(8);
        padded[..n].copy_from_slice(&sid[..n]);
        bool::from(received.ct_eq(&padded))
    })
}
