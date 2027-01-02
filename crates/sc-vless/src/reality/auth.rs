use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Sha256, Sha512};
use subtle::ConstantTimeEq;

use crate::error::VlessError;

pub use crate::reality::cert::{build_reality_cert, extract_cert_ed25519_and_sig};

const REALITY_INFO: &[u8] = b"REALITY";
const REALITY_VER: [u8; 3] = [1, 8, 24];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealityAuthPayload {
    pub version: [u8; 3],
    pub unix_ts: u32,
    pub short_id: [u8; 8],
}

pub fn derive_auth_key(shared: &[u8; 32], random_salt: &[u8; 20]) -> Result<[u8; 32], VlessError> {
    let hk = Hkdf::<Sha256>::new(Some(random_salt), shared);
    let mut key = [0u8; 32];
    hk.expand(REALITY_INFO, &mut key)
        .map_err(|_| VlessError::RealityAuth("hkdf expand failed".into()))?;
    Ok(key)
}

pub fn seal_session_id(
    auth_key: &[u8; 32],
    nonce12: &[u8; 12],
    short_id: &[u8],
    unix_ts: u32,
    ch_zero_sid_aad: &[u8],
) -> Result<[u8; 32], VlessError> {
    if short_id.len() > 8 {
        return Err(VlessError::RealityAuth("short_id exceeds 8 bytes".into()));
    }
    let mut plain = [0u8; 16];
    plain[0..3].copy_from_slice(&REALITY_VER);
    plain[3] = 0;
    plain[4..8].copy_from_slice(&unix_ts.to_be_bytes());
    plain[8..8 + short_id.len()].copy_from_slice(short_id);

    let cipher = Aes256Gcm::new_from_slice(auth_key)
        .map_err(|_| VlessError::RealityAuth("aes key init failed".into()))?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(nonce12),
            Payload {
                msg: &plain,
                aad: ch_zero_sid_aad,
            },
        )
        .map_err(|_| VlessError::RealityAuth("session_id seal failed".into()))?;
    ct.try_into()
        .map_err(|_| VlessError::RealityAuth("unexpected session_id size".into()))
}

pub fn open_session_id(
    auth_key: &[u8; 32],
    nonce12: &[u8; 12],
    session_id: &[u8; 32],
    ch_zero_sid_aad: &[u8],
) -> Result<RealityAuthPayload, VlessError> {
    let cipher = Aes256Gcm::new_from_slice(auth_key)
        .map_err(|_| VlessError::RealityAuth("aes key init failed".into()))?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(nonce12),
            Payload {
                msg: session_id,
                aad: ch_zero_sid_aad,
            },
        )
        .map_err(|_| VlessError::RealityAuth("session_id auth tag mismatch".into()))?;
    if plain.len() != 16 {
        return Err(VlessError::RealityAuth("invalid auth payload len".into()));
    }
    let version = [plain[0], plain[1], plain[2]];
    if version[0] == 0 {
        return Err(VlessError::RealityAuth("invalid reality version".into()));
    }
    let unix_ts = u32::from_be_bytes([plain[4], plain[5], plain[6], plain[7]]);
    let mut short_id = [0u8; 8];
    short_id.copy_from_slice(&plain[8..16]);
    Ok(RealityAuthPayload {
        version,
        unix_ts,
        short_id,
    })
}

pub fn compute_cert_hmac(auth_key: &[u8; 32], leaf_ed25519_pub: &[u8; 32]) -> [u8; 64] {
    let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(auth_key).expect("hmac accepts any key");
    mac.update(leaf_ed25519_pub);
    mac.finalize().into_bytes().into()
}

pub fn verify_cert_hmac(
    auth_key: &[u8; 32],
    leaf_ed25519_pub: &[u8; 32],
    signature: &[u8],
) -> bool {
    if signature.len() != 64 {
        return false;
    }
    let expected = compute_cert_hmac(auth_key, leaf_ed25519_pub);
    bool::from(expected.ct_eq(signature))
}
