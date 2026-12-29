#![allow(dead_code)]

use aes::Aes128;
use cipher::{BlockEncrypt, KeyInit, KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use sc_cenc::Subsample;

pub fn encrypt_cenc(key: &[u8; 16], iv: &[u8], data: &mut [u8], subs: Option<&[Subsample]>) {
    let mut iv16 = [0u8; 16];
    iv16[..iv.len()].copy_from_slice(iv);
    let mut cipher = Ctr128BE::<Aes128>::new(key.into(), &iv16.into());
    if let Some(subs) = subs {
        let mut pos = 0usize;
        for s in subs {
            pos += s.clear_bytes as usize;
            let end = pos + s.encrypted_bytes as usize;
            cipher.apply_keystream(&mut data[pos..end]);
            pos = end;
        }
    } else {
        cipher.apply_keystream(data);
    }
}

pub fn encrypt_cbcs(
    key: &[u8; 16],
    iv: &[u8],
    data: &mut [u8],
    crypt_blocks: u8,
    skip_blocks: u8,
    subs: Option<&[Subsample]>,
) {
    let mut iv16 = [0u8; 16];
    iv16[..iv.len()].copy_from_slice(iv);
    let cipher = Aes128::new(key.into());
    if let Some(subs) = subs {
        let mut pos = 0usize;
        for s in subs {
            pos += s.clear_bytes as usize;
            let end = pos + s.encrypted_bytes as usize;
            encrypt_cbcs_range(
                &cipher,
                iv16,
                &mut data[pos..end],
                crypt_blocks,
                skip_blocks,
            );
            pos = end;
        }
    } else {
        encrypt_cbcs_range(&cipher, iv16, data, crypt_blocks, skip_blocks);
    }
}

fn encrypt_cbcs_range(
    cipher: &Aes128,
    iv: [u8; 16],
    data: &mut [u8],
    crypt_blocks: u8,
    skip_blocks: u8,
) {
    let pattern_mode = crypt_blocks > 0 && skip_blocks > 0;
    let period = crypt_blocks as usize + skip_blocks as usize;
    let full_blocks = data.len() / 16;
    let mut prev = iv;

    for idx in 0..full_blocks {
        if pattern_mode && (idx % period) >= crypt_blocks as usize {
            continue;
        }
        let chunk = &mut data[idx * 16..(idx + 1) * 16];
        let mut xored = [0u8; 16];
        for i in 0..16 {
            xored[i] = chunk[i] ^ prev[i];
        }
        let mut block = aes::Block::from(xored);
        cipher.encrypt_block(&mut block);
        chunk.copy_from_slice(&block);
        prev.copy_from_slice(&block);
    }
}

pub fn encrypt_hls_aes128(plaintext: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
    let pad_len = 16 - (plaintext.len() % 16);
    let mut buf = Vec::with_capacity(plaintext.len() + pad_len);
    buf.extend_from_slice(plaintext);
    buf.resize(plaintext.len() + pad_len, pad_len as u8);
    let cipher = Aes128::new(key.into());
    encrypt_cbcs_range(&cipher, *iv, &mut buf, 0, 0);
    buf
}
