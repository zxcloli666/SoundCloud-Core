#![allow(dead_code)]

use aes::Aes128;
use cipher::{BlockEncrypt, KeyInit, KeyIvInit, StreamCipher};
use ctr::Ctr128BE;

pub fn encrypt_hls_aes128(plaintext: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
    let pad = 16 - (plaintext.len() % 16);
    let mut buf = Vec::with_capacity(plaintext.len() + pad);
    buf.extend_from_slice(plaintext);
    buf.resize(plaintext.len() + pad, pad as u8);
    let cipher = Aes128::new(key.into());
    let mut prev = *iv;
    for chunk in buf.as_chunks_mut::<16>().0.iter_mut() {
        let mut xored = [0u8; 16];
        for i in 0..16 {
            xored[i] = chunk[i] ^ prev[i];
        }
        let mut block = aes::Block::from(xored);
        cipher.encrypt_block(&mut block);
        chunk.copy_from_slice(&block);
        prev.copy_from_slice(&block);
    }
    buf
}

pub fn build_cenc_fmp4(key: &[u8; 16], sample_plain: &[u8], iv8: &[u8; 8]) -> (Vec<u8>, Vec<u8>) {
    let mk = |kind: &[u8; 4], payload: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(payload.len() + 8);
        out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    };
    let mk_full = |kind: &[u8; 4], flags: u32, body: &[u8]| -> Vec<u8> {
        let mut p = Vec::with_capacity(body.len() + 4);
        let f = flags.to_be_bytes();
        p.push(0);
        p.extend_from_slice(&f[1..4]);
        p.extend_from_slice(body);
        mk(kind, &p)
    };

    let frma = mk(b"frma", b"mp4a");
    let schm = mk_full(b"schm", 0, b"cenc\x00\x01\x00\x00");
    let mut tenc_body = vec![0, 0, 1, 8];
    tenc_body.extend_from_slice(&[0x22u8; 16]);
    let tenc = mk_full(b"tenc", 0, &tenc_body);
    let sinf = mk(b"sinf", &[frma, schm, mk(b"schi", &tenc)].concat());
    let esds = mk_full(b"esds", 0, &[0x03, 0x05, 0x00]);
    let mut enca_p = vec![0u8; 28];
    enca_p.extend_from_slice(&esds);
    enca_p.extend_from_slice(&sinf);
    let stsd = mk_full(
        b"stsd",
        0,
        &[&1u32.to_be_bytes()[..], &mk(b"enca", &enca_p)].concat(),
    );
    let moov = mk(
        b"moov",
        &mk(b"trak", &mk(b"mdia", &mk(b"minf", &mk(b"stbl", &stsd)))),
    );
    let init = [mk(b"ftyp", b"isom\0\0\x02\0isom"), moov].concat();

    let mut enc_sample = sample_plain.to_vec();
    let mut iv16 = [0u8; 16];
    iv16[..8].copy_from_slice(iv8);
    Ctr128BE::<Aes128>::new(key.into(), &iv16.into()).apply_keystream(&mut enc_sample);

    let mfhd = mk_full(b"mfhd", 0, &1u32.to_be_bytes());
    let tfhd = mk_full(b"tfhd", 0x020000, &1u32.to_be_bytes());
    let mut senc_body = Vec::new();
    senc_body.extend_from_slice(&1u32.to_be_bytes());
    senc_body.extend_from_slice(iv8);
    let senc = mk_full(b"senc", 0, &senc_body);
    let trun_len = 12 + 4 + 4 + 4;
    let moof_len = 8 + mfhd.len() + 8 + tfhd.len() + trun_len + senc.len();
    let mut trun_body = Vec::new();
    trun_body.extend_from_slice(&1u32.to_be_bytes());
    trun_body.extend_from_slice(&((moof_len + 8) as i32).to_be_bytes());
    trun_body.extend_from_slice(&(enc_sample.len() as u32).to_be_bytes());
    let trun = mk_full(b"trun", 0x000201, &trun_body);
    let moof = mk(
        b"moof",
        &[mfhd, mk(b"traf", &[tfhd, trun, senc].concat())].concat(),
    );
    let mdat = mk(b"mdat", &enc_sample);
    (init, [moof, mdat].concat())
}
