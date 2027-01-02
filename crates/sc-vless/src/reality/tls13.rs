use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::VlessError;

pub const SUITE_AES_128_GCM_SHA256: u16 = 0x1301;
pub const SUITE_CHACHA20_POLY1305_SHA256: u16 = 0x1303;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tls13Suite {
    Aes128GcmSha256,
    ChaCha20Poly1305Sha256,
}

impl Tls13Suite {
    pub fn from_u16(id: u16) -> Option<Self> {
        match id {
            SUITE_AES_128_GCM_SHA256 => Some(Self::Aes128GcmSha256),
            SUITE_CHACHA20_POLY1305_SHA256 => Some(Self::ChaCha20Poly1305Sha256),
            _ => None,
        }
    }

    pub fn id(self) -> u16 {
        match self {
            Self::Aes128GcmSha256 => SUITE_AES_128_GCM_SHA256,
            Self::ChaCha20Poly1305Sha256 => SUITE_CHACHA20_POLY1305_SHA256,
        }
    }

    pub fn key_len(self) -> usize {
        match self {
            Self::Aes128GcmSha256 => 16,
            Self::ChaCha20Poly1305Sha256 => 32,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TrafficKeys {
    pub suite: Tls13Suite,
    pub key: Vec<u8>,
    pub iv: [u8; 12],
}

pub struct HandshakeSecrets {
    pub handshake_secret: [u8; 32],
    pub client_hs_secret: [u8; 32],
    pub server_hs_secret: [u8; 32],
}

pub struct AppSecrets {
    pub client_app_secret: [u8; 32],
    pub server_app_secret: [u8; 32],
}

pub fn empty_sha256() -> [u8; 32] {
    Sha256::digest([]).into()
}

pub fn hkdf_extract(salt: &[u8], ikm: &[u8]) -> [u8; 32] {
    let (prk, _) = Hkdf::<Sha256>::extract(Some(salt), ikm);
    prk.into()
}

pub fn hkdf_expand_label(
    secret: &[u8; 32],
    label: &[u8],
    context: &[u8],
    out_len: usize,
) -> Result<Vec<u8>, VlessError> {
    let full_label_len = 6 + label.len();
    let mut info = Vec::with_capacity(2 + 1 + full_label_len + 1 + context.len());
    info.extend_from_slice(&(out_len as u16).to_be_bytes());
    info.push(full_label_len as u8);
    info.extend_from_slice(b"tls13 ");
    info.extend_from_slice(label);
    info.push(context.len() as u8);
    info.extend_from_slice(context);

    let hk = Hkdf::<Sha256>::from_prk(secret)
        .map_err(|_| VlessError::Tls("hkdf from_prk failed".into()))?;
    let mut out = vec![0u8; out_len];
    hk.expand(&info, &mut out)
        .map_err(|_| VlessError::Tls("hkdf expand label failed".into()))?;
    Ok(out)
}

fn expand_32(secret: &[u8; 32], label: &[u8], context: &[u8]) -> Result<[u8; 32], VlessError> {
    hkdf_expand_label(secret, label, context, 32)?
        .try_into()
        .map_err(|_| VlessError::Tls("expected 32 byte secret".into()))
}

pub fn derive_handshake_secrets(
    ecdhe_shared: &[u8; 32],
    ch_sh_hash: &[u8; 32],
) -> Result<HandshakeSecrets, VlessError> {
    let zeros = [0u8; 32];
    let early_secret = hkdf_extract(&zeros, &zeros);
    let derived = expand_32(&early_secret, b"derived", &empty_sha256())?;
    let handshake_secret = hkdf_extract(&derived, ecdhe_shared);
    let client_hs_secret = expand_32(&handshake_secret, b"c hs traffic", ch_sh_hash)?;
    let server_hs_secret = expand_32(&handshake_secret, b"s hs traffic", ch_sh_hash)?;
    Ok(HandshakeSecrets {
        handshake_secret,
        client_hs_secret,
        server_hs_secret,
    })
}

pub fn derive_app_secrets(
    handshake_secret: &[u8; 32],
    sf_transcript_hash: &[u8; 32],
) -> Result<AppSecrets, VlessError> {
    let zeros = [0u8; 32];
    let derived = expand_32(handshake_secret, b"derived", &empty_sha256())?;
    let master_secret = hkdf_extract(&derived, &zeros);
    let client_app_secret = expand_32(&master_secret, b"c ap traffic", sf_transcript_hash)?;
    let server_app_secret = expand_32(&master_secret, b"s ap traffic", sf_transcript_hash)?;
    Ok(AppSecrets {
        client_app_secret,
        server_app_secret,
    })
}

pub fn derive_traffic_keys(
    secret: &[u8; 32],
    suite: Tls13Suite,
) -> Result<TrafficKeys, VlessError> {
    let key = hkdf_expand_label(secret, b"key", &[], suite.key_len())?;
    let iv: [u8; 12] = hkdf_expand_label(secret, b"iv", &[], 12)?
        .try_into()
        .map_err(|_| VlessError::Tls("invalid iv len".into()))?;
    Ok(TrafficKeys { suite, key, iv })
}

pub fn compute_finished(base_secret: &[u8; 32], transcript_hash: &[u8; 32]) -> Result<[u8; 32], VlessError> {
    let finished_key = expand_32(base_secret, b"finished", &[])?;
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(&finished_key).expect("hmac accepts any key");
    mac.update(transcript_hash);
    Ok(mac.finalize().into_bytes().into())
}

pub fn verify_finished(
    base_secret: &[u8; 32],
    transcript_hash: &[u8; 32],
    received: &[u8],
) -> Result<bool, VlessError> {
    if received.len() != 32 {
        return Ok(false);
    }
    let expected = compute_finished(base_secret, transcript_hash)?;
    Ok(bool::from(expected.ct_eq(received)))
}

pub fn cert_verify_input(transcript_hash: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + 34 + 32);
    out.extend_from_slice(&[0x20u8; 64]);
    out.extend_from_slice(b"TLS 1.3, server CertificateVerify\0");
    out.extend_from_slice(transcript_hash);
    out
}

pub fn wrap_handshake_msg(msg_type: u8, body: &[u8]) -> Vec<u8> {
    let len = body.len();
    let mut out = Vec::with_capacity(4 + len);
    out.push(msg_type);
    out.push(((len >> 16) & 0xff) as u8);
    out.push(((len >> 8) & 0xff) as u8);
    out.push((len & 0xff) as u8);
    out.extend_from_slice(body);
    out
}
