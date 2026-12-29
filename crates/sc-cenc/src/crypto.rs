use aes::Aes128;
use cipher::{BlockDecrypt, KeyInit, KeyIvInit, StreamCipher};
use ctr::Ctr128BE;

use crate::error::{CencError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subsample {
    pub clear_bytes: u16,
    pub encrypted_bytes: u32,
}

pub fn expand_iv(iv: &[u8]) -> Result<[u8; 16]> {
    match iv.len() {
        8 => {
            let mut full = [0u8; 16];
            full[..8].copy_from_slice(iv);
            Ok(full)
        }
        16 => {
            let mut full = [0u8; 16];
            full.copy_from_slice(iv);
            Ok(full)
        }
        _ => Err(CencError::InvalidEncryptionInfo("iv must be 8 or 16 bytes")),
    }
}

pub fn decrypt_cenc_ctr(
    key: &[u8; 16],
    iv: &[u8],
    data: &mut [u8],
    subsamples: Option<&[Subsample]>,
) -> Result<()> {
    let iv16 = expand_iv(iv)?;
    let mut cipher = Ctr128BE::<Aes128>::new(key.into(), &iv16.into());
    if let Some(subs) = subsamples {
        let mut pos = 0usize;
        for sub in subs {
            pos = pos
                .checked_add(sub.clear_bytes as usize)
                .ok_or(CencError::SegmentTruncated)?;
            let enc =
                usize::try_from(sub.encrypted_bytes).map_err(|_| CencError::SegmentTruncated)?;
            let end = pos.checked_add(enc).ok_or(CencError::SegmentTruncated)?;
            if end > data.len() {
                return Err(CencError::SegmentTruncated);
            }
            cipher.apply_keystream(&mut data[pos..end]);
            pos = end;
        }
    } else {
        cipher.apply_keystream(data);
    }
    Ok(())
}

pub fn decrypt_cbcs_cbc(
    key: &[u8; 16],
    iv: &[u8],
    data: &mut [u8],
    crypt_blocks: u8,
    skip_blocks: u8,
    subsamples: Option<&[Subsample]>,
) -> Result<()> {
    let iv16 = expand_iv(iv)?;
    let cipher = Aes128::new(key.into());
    if let Some(subs) = subsamples {
        let mut pos = 0usize;
        for sub in subs {
            pos = pos
                .checked_add(sub.clear_bytes as usize)
                .ok_or(CencError::SegmentTruncated)?;
            let enc =
                usize::try_from(sub.encrypted_bytes).map_err(|_| CencError::SegmentTruncated)?;
            let end = pos.checked_add(enc).ok_or(CencError::SegmentTruncated)?;
            if end > data.len() {
                return Err(CencError::SegmentTruncated);
            }
            decrypt_cbcs_range(
                &cipher,
                iv16,
                &mut data[pos..end],
                crypt_blocks,
                skip_blocks,
            );
            pos = end;
        }
    } else {
        decrypt_cbcs_range(&cipher, iv16, data, crypt_blocks, skip_blocks);
    }
    Ok(())
}

fn decrypt_cbcs_range(
    cipher: &Aes128,
    iv: [u8; 16],
    data: &mut [u8],
    crypt_blocks: u8,
    skip_blocks: u8,
) {
    if crypt_blocks == 0 && skip_blocks > 0 {
        return;
    }
    let pattern_mode = crypt_blocks > 0 && skip_blocks > 0;
    let period = crypt_blocks as usize + skip_blocks as usize;
    let full_blocks = data.len() / 16;
    let mut prev = iv;

    for block_idx in 0..full_blocks {
        if pattern_mode && (block_idx % period) >= crypt_blocks as usize {
            continue;
        }
        let chunk = &mut data[block_idx * 16..(block_idx + 1) * 16];
        let mut ct = [0u8; 16];
        ct.copy_from_slice(chunk);
        let mut block = aes::Block::from(ct);
        cipher.decrypt_block(&mut block);
        for i in 0..16 {
            chunk[i] = block[i] ^ prev[i];
        }
        prev = ct;
    }
}

pub fn decrypt_hls_aes128(segment: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Result<Vec<u8>> {
    if segment.is_empty() || !segment.len().is_multiple_of(16) {
        return Err(CencError::InvalidInputLen(segment.len()));
    }
    let cipher = Aes128::new(key.into());
    let mut out = segment.to_vec();
    decrypt_cbcs_range(&cipher, *iv, &mut out, 0, 0);

    let pad = *out.last().unwrap() as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return Err(CencError::InvalidPadding);
    }
    if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err(CencError::InvalidPadding);
    }
    out.truncate(out.len() - pad);
    Ok(out)
}
