use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes128Gcm, Nonce as AesNonce};
use chacha20poly1305::{ChaCha20Poly1305, Nonce as ChaNonce};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::VlessError;
use crate::reality::tls13::{Tls13Suite, TrafficKeys};

pub(crate) const MAX_PLAINTEXT_CHUNK: usize = 16 * 1024;
pub(crate) const MAX_CIPHERTEXT_RECORD: usize = 16 * 1024 + 256;

enum AeadKey {
    Aes128(Box<Aes128Gcm>),
    ChaCha20(Box<ChaCha20Poly1305>),
}

pub struct Tls13RecordCipher {
    aead: AeadKey,
    iv: [u8; 12],
    seq: u64,
}

impl Tls13RecordCipher {
    pub fn new(keys: &TrafficKeys) -> Result<Self, VlessError> {
        let aead = match keys.suite {
            Tls13Suite::Aes128GcmSha256 => AeadKey::Aes128(Box::new(
                Aes128Gcm::new_from_slice(&keys.key)
                    .map_err(|_| VlessError::Tls("bad aes-128 key".into()))?,
            )),
            Tls13Suite::ChaCha20Poly1305Sha256 => AeadKey::ChaCha20(Box::new(
                ChaCha20Poly1305::new_from_slice(&keys.key)
                    .map_err(|_| VlessError::Tls("bad chacha20 key".into()))?,
            )),
        };
        Ok(Self {
            aead,
            iv: keys.iv,
            seq: 0,
        })
    }

    fn next_nonce(&mut self) -> [u8; 12] {
        let mut nonce = self.iv;
        let seq_be = self.seq.to_be_bytes();
        for i in 0..8 {
            nonce[4 + i] ^= seq_be[i];
        }
        self.seq = self.seq.wrapping_add(1);
        nonce
    }

    pub fn encrypt_record(
        &mut self,
        content_type: u8,
        payload: &[u8],
    ) -> Result<Vec<u8>, VlessError> {
        let mut inner = Vec::with_capacity(payload.len() + 1);
        inner.extend_from_slice(payload);
        inner.push(content_type);
        let ct_len = inner.len() + 16;
        let mut header = [0x17, 0x03, 0x03, 0, 0];
        header[3..5].copy_from_slice(&(ct_len as u16).to_be_bytes());
        let nonce = self.next_nonce();
        let ct = match &self.aead {
            AeadKey::Aes128(c) => c.encrypt(
                AesNonce::from_slice(&nonce),
                Payload {
                    msg: &inner,
                    aad: &header,
                },
            ),
            AeadKey::ChaCha20(c) => c.encrypt(
                ChaNonce::from_slice(&nonce),
                Payload {
                    msg: &inner,
                    aad: &header,
                },
            ),
        }
        .map_err(|_| VlessError::Tls("record encrypt failed".into()))?;
        let mut out = Vec::with_capacity(5 + ct.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    pub fn decrypt_record(
        &mut self,
        header: &[u8; 5],
        ciphertext: &[u8],
    ) -> Result<(u8, Vec<u8>), VlessError> {
        let nonce = self.next_nonce();
        let mut plain = match &self.aead {
            AeadKey::Aes128(c) => c.decrypt(
                AesNonce::from_slice(&nonce),
                Payload {
                    msg: ciphertext,
                    aad: header,
                },
            ),
            AeadKey::ChaCha20(c) => c.decrypt(
                ChaNonce::from_slice(&nonce),
                Payload {
                    msg: ciphertext,
                    aad: header,
                },
            ),
        }
        .map_err(|_| VlessError::Tls("record decrypt failed".into()))?;
        while plain.last() == Some(&0) {
            plain.pop();
        }
        let content_type = plain
            .pop()
            .ok_or_else(|| VlessError::Tls("empty inner tls record".into()))?;
        Ok((content_type, plain))
    }
}

pub async fn read_tls_record<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<([u8; 5], Vec<u8>), VlessError> {
    let mut header = [0u8; 5];
    reader.read_exact(&mut header).await?;
    let len = u16::from_be_bytes([header[3], header[4]]) as usize;
    if len > MAX_CIPHERTEXT_RECORD {
        return Err(VlessError::Tls("tls record exceeds limit".into()));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    Ok((header, body))
}

pub async fn write_encrypted_record<W: AsyncWrite + Unpin>(
    writer: &mut W,
    cipher: &mut Tls13RecordCipher,
    content_type: u8,
    payload: &[u8],
) -> Result<(), VlessError> {
    let rec = cipher.encrypt_record(content_type, payload)?;
    writer.write_all(&rec).await?;
    Ok(())
}
