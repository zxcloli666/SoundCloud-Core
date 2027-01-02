use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use ed25519_dalek::{SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::VlessError;

const USER_ID_DOMAIN: &[u8] = b"sc-vpn-user-id-v1:";

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct EphemeralKeypair {
    secret: [u8; 32],
    #[zeroize(skip)]
    public: [u8; 32],
}

impl fmt::Debug for EphemeralKeypair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EphemeralKeypair")
            .field("secret", &"<redacted>")
            .field("public_len", &32)
            .finish()
    }
}

impl EphemeralKeypair {
    pub fn generate() -> Result<Self, VlessError> {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|e| VlessError::Crypto(e.to_string()))?;
        Ok(Self::from_secret(secret))
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        let sk = StaticSecret::from(secret);
        let pk = PublicKey::from(&sk).to_bytes();
        Self { secret, public: pk }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    pub(crate) fn diffie_hellman(&self, peer_pk: &[u8; 32]) -> Result<[u8; 32], VlessError> {
        let sk = StaticSecret::from(self.secret);
        let shared = sk.diffie_hellman(&PublicKey::from(*peer_pk)).to_bytes();
        if shared.iter().all(|&b| b == 0) {
            return Err(VlessError::Crypto("degenerate x25519 shared secret".into()));
        }
        Ok(shared)
    }
}

#[derive(Clone, Default)]
pub struct VerifyKeyRing(Vec<(String, VerifyingKey)>);

impl fmt::Debug for VerifyKeyRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kids: Vec<&str> = self.0.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_tuple("VerifyKeyRing").field(&kids).finish()
    }
}

impl VerifyKeyRing {
    pub fn from_pair(kid: impl Into<String>, key: VerifyingKey) -> Self {
        Self(vec![(kid.into(), key)])
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn find(&self, kid: &str) -> Option<&VerifyingKey> {
        self.0.iter().find(|(k, _)| k == kid).map(|(_, v)| v)
    }
}

#[derive(Clone, Default)]
pub struct SigningKeyRing(Vec<(String, SigningKey)>);

impl fmt::Debug for SigningKeyRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kids: Vec<&str> = self.0.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_tuple("SigningKeyRing").field(&kids).finish()
    }
}

impl SigningKeyRing {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn find(&self, kid: &str) -> Option<&SigningKey> {
        self.0.iter().find(|(k, _)| k == kid).map(|(_, v)| v)
    }
}

pub fn parse_verify_keys(csv: &str) -> Result<VerifyKeyRing, VlessError> {
    let mut keys = Vec::new();
    for entry in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (kid, raw) = split_kid_pair(entry)?;
        let bytes = decode_key32(raw)?;
        let vk = VerifyingKey::from_bytes(&bytes)
            .map_err(|_| VlessError::Envelope(format!("invalid ed25519 verify key for {kid}")))?;
        keys.push((kid.to_owned(), vk));
    }
    Ok(VerifyKeyRing(keys))
}

pub fn parse_signing_keys(csv: &str) -> Result<SigningKeyRing, VlessError> {
    let mut keys = Vec::new();
    for entry in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (kid, raw) = split_kid_pair(entry)?;
        let mut bytes = decode_key32(raw)?;
        let sk = SigningKey::from_bytes(&bytes);
        bytes.zeroize();
        keys.push((kid.to_owned(), sk));
    }
    Ok(SigningKeyRing(keys))
}

pub fn hash_user_id(user_id: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(USER_ID_DOMAIN);
    h.update(user_id.as_bytes());
    h.finalize().into()
}

pub(crate) fn validate_kid(kid: &str) -> Result<(), VlessError> {
    if kid.is_empty() || kid.len() > 64 || !kid.is_ascii() {
        return Err(VlessError::Envelope("invalid signing kid".into()));
    }
    Ok(())
}

fn split_kid_pair(entry: &str) -> Result<(&str, &str), VlessError> {
    let (kid, raw) = entry
        .split_once(':')
        .ok_or_else(|| VlessError::Envelope("key entry must be kid:base64".into()))?;
    let kid = kid.trim();
    validate_kid(kid)?;
    Ok((kid, raw.trim()))
}

fn decode_key32(raw: &str) -> Result<[u8; 32], VlessError> {
    let bytes = STANDARD
        .decode(raw)
        .or_else(|_| STANDARD_NO_PAD.decode(raw))
        .or_else(|_| URL_SAFE.decode(raw))
        .or_else(|_| URL_SAFE_NO_PAD.decode(raw))
        .map_err(|_| VlessError::Envelope("invalid base64 key".into()))?;
    bytes
        .try_into()
        .map_err(|_| VlessError::Envelope("key must be 32 bytes".into()))
}
