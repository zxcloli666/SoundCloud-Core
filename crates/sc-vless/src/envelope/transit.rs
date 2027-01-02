use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::envelope::decode::decode_bundle;
use crate::envelope::encode::encode_bundle;
use crate::envelope::keys::{EphemeralKeypair, VerifyKeyRing, validate_kid};
use crate::envelope::types::VpnBundle;
use crate::error::VlessError;

const ENV_MAGIC: &[u8; 4] = b"SCVE";
const ENV_VER: u8 = 1;
const LIST_INFO_PREFIX: &[u8] = b"sc-vpn-list-v1";
const SIG_DOMAIN: &[u8] = b"sc-vpn-env-sig-v1";
const SIG_LEN: usize = 64;

pub fn seal_bundle(
    bundle: &VpnBundle,
    client_eph_pk: &[u8; 32],
    user_id_hash: &[u8; 32],
    signing_kid: &str,
    signing_key: &SigningKey,
) -> Result<Vec<u8>, VlessError> {
    validate_kid(signing_kid)?;
    let server_eph = EphemeralKeypair::generate()?;
    let mut shared = server_eph.diffie_hellman(client_eph_pk)?;
    let mut key =
        derive_transit_key(&shared, client_eph_pk, &server_eph.public_key(), user_id_hash)?;
    shared.zeroize();

    let mut nonce_bytes = [0u8; 24];
    getrandom::fill(&mut nonce_bytes).map_err(|e| VlessError::Crypto(e.to_string()))?;

    let mut header = Vec::with_capacity(6 + signing_kid.len() + 32 + 24);
    header.extend_from_slice(ENV_MAGIC);
    header.push(ENV_VER);
    header.push(signing_kid.len() as u8);
    header.extend_from_slice(signing_kid.as_bytes());
    header.extend_from_slice(&server_eph.public_key());
    header.extend_from_slice(&nonce_bytes);

    let mut plaintext = encode_bundle(bundle)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: &header,
            },
        )
        .map_err(|_| VlessError::Crypto("envelope encryption failed".into()))?;
    plaintext.zeroize();
    key.zeroize();

    let sig_input = build_sig_input(&header, &ciphertext);
    let sig = signing_key.sign(&sig_input);

    let mut out = Vec::with_capacity(header.len() + SIG_LEN + ciphertext.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&sig.to_bytes());
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn open_bundle(
    envelope: &[u8],
    client_eph_sk: EphemeralKeypair,
    user_id_hash: &[u8; 32],
    verify_keys: &VerifyKeyRing,
    now_unix: i64,
) -> Result<VpnBundle, VlessError> {
    if envelope.len() < 6 {
        return Err(VlessError::Envelope("envelope too short".into()));
    }
    if &envelope[0..4] != ENV_MAGIC {
        return Err(VlessError::Envelope("bad envelope magic".into()));
    }
    if envelope[4] != ENV_VER {
        return Err(VlessError::Envelope("unsupported envelope version".into()));
    }
    let kid_len = envelope[5] as usize;
    if kid_len == 0 || kid_len > 64 {
        return Err(VlessError::Envelope("invalid kid length".into()));
    }
    let header_len = 6 + kid_len + 32 + 24;
    if envelope.len() < header_len + SIG_LEN + 16 {
        return Err(VlessError::Envelope("truncated envelope".into()));
    }

    let header = &envelope[..header_len];
    let kid = std::str::from_utf8(&header[6..6 + kid_len])
        .map_err(|_| VlessError::Envelope("non-utf8 kid".into()))?;
    let server_eph_pk: [u8; 32] = header[6 + kid_len..6 + kid_len + 32]
        .try_into()
        .map_err(|_| VlessError::Envelope("bad server pk".into()))?;
    let nonce_bytes: [u8; 24] = header[6 + kid_len + 32..header_len]
        .try_into()
        .map_err(|_| VlessError::Envelope("bad nonce".into()))?;
    let sig_bytes = &envelope[header_len..header_len + SIG_LEN];
    let ciphertext = &envelope[header_len + SIG_LEN..];

    let vk = verify_keys
        .find(kid)
        .ok_or_else(|| VlessError::UnknownKeyId(kid.to_owned()))?;
    let sig = Signature::from_slice(sig_bytes).map_err(|_| VlessError::InvalidSignature)?;
    let sig_input = build_sig_input(header, ciphertext);
    vk.verify(&sig_input, &sig)
        .map_err(|_| VlessError::InvalidSignature)?;

    let mut shared = client_eph_sk.diffie_hellman(&server_eph_pk)?;
    let mut key = derive_transit_key(
        &shared,
        &client_eph_sk.public_key(),
        &server_eph_pk,
        user_id_hash,
    )?;
    shared.zeroize();

    let cipher = XChaCha20Poly1305::new((&key).into());
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: header,
            },
        )
        .map_err(|_| VlessError::Crypto("envelope decryption failed".into()))?;
    key.zeroize();

    let bundle = decode_bundle(&plaintext);
    plaintext.zeroize();
    let bundle = bundle?;
    if bundle.expires_at < now_unix {
        return Err(VlessError::Expired);
    }
    Ok(bundle)
}

fn derive_transit_key(
    shared: &[u8; 32],
    client_eph_pk: &[u8; 32],
    server_eph_pk: &[u8; 32],
    user_id_hash: &[u8; 32],
) -> Result<[u8; 32], VlessError> {
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(client_eph_pk);
    salt[32..].copy_from_slice(server_eph_pk);
    let mut info = Vec::with_capacity(LIST_INFO_PREFIX.len() + 32);
    info.extend_from_slice(LIST_INFO_PREFIX);
    info.extend_from_slice(user_id_hash);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared);
    let mut key = [0u8; 32];
    hk.expand(&info, &mut key)
        .map_err(|_| VlessError::Crypto("hkdf expand failed".into()))?;
    Ok(key)
}

fn build_sig_input(header: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let ct_hash: [u8; 32] = Sha256::digest(ciphertext).into();
    let mut out = Vec::with_capacity(SIG_DOMAIN.len() + header.len() + 32);
    out.extend_from_slice(SIG_DOMAIN);
    out.extend_from_slice(header);
    out.extend_from_slice(&ct_hash);
    out
}
