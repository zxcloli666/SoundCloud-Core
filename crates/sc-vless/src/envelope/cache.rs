use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroize;

use crate::envelope::decode::decode_bundle;
use crate::envelope::encode::encode_bundle;
use crate::envelope::types::VpnBundle;
use crate::error::VlessError;

const CACHE_MAGIC: &[u8; 4] = b"SCVC";
const CACHE_VER: u8 = 1;
const CACHE_INFO_PREFIX: &[u8] = b"sc-vpn-cache-v1";

const APP_DOMAIN_SALT: [u8; 32] = [
    0x73, 0x63, 0x2d, 0x76, 0x70, 0x6e, 0x2d, 0x63, 0x61, 0x63, 0x68, 0x65, 0x2d, 0x73, 0x61, 0x6c,
    0x74, 0x2d, 0x32, 0x30, 0x32, 0x37, 0x2d, 0x76, 0x31, 0x00, 0x91, 0x4b, 0xd7, 0x22, 0xe8, 0x5c,
];

const APP_DOMAIN_KEY: [u8; 32] = [
    0x4a, 0x9c, 0x17, 0xe3, 0x81, 0x55, 0x2f, 0xd0, 0x6b, 0xc4, 0x08, 0x7e, 0x39, 0xa2, 0xf6, 0x11,
    0x5d, 0x88, 0xb3, 0x40, 0xce, 0x27, 0x95, 0x0a, 0xf1, 0x63, 0xd9, 0x4e, 0x1c, 0x77, 0xaa, 0x52,
];

pub fn seal_local_cache(
    bundle: &VpnBundle,
    device_key: &[u8],
    user_id_hash: &[u8; 32],
) -> Result<Vec<u8>, VlessError> {
    if device_key.is_empty() {
        return Err(VlessError::Crypto("device key must not be empty".into()));
    }
    let mut key = derive_cache_key(device_key, user_id_hash)?;
    let mut nonce_bytes = [0u8; 24];
    getrandom::fill(&mut nonce_bytes).map_err(|e| VlessError::Crypto(e.to_string()))?;

    let aad = build_cache_aad(user_id_hash);
    let mut plaintext = encode_bundle(bundle)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| VlessError::Crypto("local cache encryption failed".into()))?;
    plaintext.zeroize();
    key.zeroize();

    let mut out = Vec::with_capacity(5 + 24 + ciphertext.len());
    out.extend_from_slice(CACHE_MAGIC);
    out.push(CACHE_VER);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn open_local_cache(
    blob: &[u8],
    device_key: &[u8],
    user_id_hash: &[u8; 32],
) -> Result<VpnBundle, VlessError> {
    if device_key.is_empty() {
        return Err(VlessError::Crypto("device key must not be empty".into()));
    }
    if blob.len() < 5 + 24 + 16 {
        return Err(VlessError::Envelope("local cache blob too short".into()));
    }
    if &blob[0..4] != CACHE_MAGIC {
        return Err(VlessError::Envelope("bad local cache magic".into()));
    }
    if blob[4] != CACHE_VER {
        return Err(VlessError::Envelope("unsupported local cache version".into()));
    }
    let nonce_bytes = &blob[5..29];
    let ciphertext = &blob[29..];

    let mut key = derive_cache_key(device_key, user_id_hash)?;
    let aad = build_cache_aad(user_id_hash);
    let cipher = XChaCha20Poly1305::new((&key).into());
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| VlessError::Crypto("local cache decryption failed".into()))?;
    key.zeroize();

    let bundle = decode_bundle(&plaintext);
    plaintext.zeroize();
    bundle
}

fn derive_cache_key(device_key: &[u8], user_id_hash: &[u8; 32]) -> Result<[u8; 32], VlessError> {
    let mut ikm = Vec::with_capacity(device_key.len() + APP_DOMAIN_KEY.len());
    ikm.extend_from_slice(device_key);
    ikm.extend_from_slice(&APP_DOMAIN_KEY);

    let mut info = Vec::with_capacity(CACHE_INFO_PREFIX.len() + 32);
    info.extend_from_slice(CACHE_INFO_PREFIX);
    info.extend_from_slice(user_id_hash);

    let hk = Hkdf::<Sha256>::new(Some(&APP_DOMAIN_SALT), &ikm);
    ikm.zeroize();
    let mut key = [0u8; 32];
    hk.expand(&info, &mut key)
        .map_err(|_| VlessError::Crypto("cache hkdf expand failed".into()))?;
    Ok(key)
}

fn build_cache_aad(user_id_hash: &[u8; 32]) -> [u8; 37] {
    let mut aad = [0u8; 37];
    aad[..4].copy_from_slice(CACHE_MAGIC);
    aad[4] = CACHE_VER;
    aad[5..37].copy_from_slice(user_id_hash);
    aad
}
