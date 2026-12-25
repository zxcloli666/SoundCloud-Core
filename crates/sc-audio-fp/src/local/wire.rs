use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::{LocalFingerprint, LocalFpHash};

pub const LOCAL_FP_VERSION: u8 = 1;

const HEADER_BYTES: usize = 8;
const ENTRY_BYTES: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LocalFpError {
    #[error("invalid base64 payload")]
    InvalidBase64,
    #[error("fingerprint payload is truncated")]
    Truncated,
    #[error("unsupported fingerprint version {0}")]
    UnsupportedVersion(u8),
    #[error("fingerprint payload length does not match entry count")]
    LengthMismatch,
}

pub fn encode_local_fp(fp: &LocalFingerprint) -> String {
    let count = fp.hashes.len().min(u16::MAX as usize);
    let mut buf = Vec::with_capacity(HEADER_BYTES + count * ENTRY_BYTES);
    buf.push(fp.version);
    buf.push(fp.flags);
    buf.extend_from_slice(&fp.duration_ms.to_le_bytes());
    buf.extend_from_slice(&(count as u16).to_le_bytes());
    for entry in fp.hashes.iter().take(count) {
        buf.extend_from_slice(&entry.hash.to_le_bytes());
        buf.extend_from_slice(&entry.offset.to_le_bytes());
    }
    STANDARD.encode(buf)
}

pub fn decode_local_fp(b64: &str) -> Result<LocalFingerprint, LocalFpError> {
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|_| LocalFpError::InvalidBase64)?;
    if bytes.len() < HEADER_BYTES {
        return Err(LocalFpError::Truncated);
    }
    let version = bytes[0];
    if version != LOCAL_FP_VERSION {
        return Err(LocalFpError::UnsupportedVersion(version));
    }
    let flags = bytes[1];
    let duration_ms = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
    let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let expected_len = HEADER_BYTES + count * ENTRY_BYTES;
    if bytes.len() != expected_len {
        return Err(LocalFpError::LengthMismatch);
    }

    let mut hashes = Vec::with_capacity(count);
    for chunk in bytes[HEADER_BYTES..].as_chunks::<ENTRY_BYTES>().0 {
        let hash = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let offset = u16::from_le_bytes([chunk[4], chunk[5]]);
        hashes.push(LocalFpHash { hash, offset });
    }

    Ok(LocalFingerprint {
        version,
        flags,
        duration_ms,
        hashes,
    })
}
