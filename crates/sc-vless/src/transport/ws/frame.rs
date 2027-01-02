use base64::Engine;
use base64::engine::general_purpose::STANDARD;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
pub(crate) const MAX_WS_FRAME: usize = 65536;

pub(crate) enum WsDecoded {
    Data(Vec<u8>),
    Control,
    Close,
}

pub(crate) fn decode_ws_frame(raw_in: &mut Vec<u8>) -> Option<WsDecoded> {
    if raw_in.len() < 2 {
        return None;
    }
    let opcode = raw_in[0] & 0x0f;
    let masked = (raw_in[1] & 0x80) != 0;
    let len7 = (raw_in[1] & 0x7f) as usize;
    let (payload_len, mut pos) = match len7 {
        0..=125 => (len7, 2),
        126 => {
            if raw_in.len() < 4 {
                return None;
            }
            (u16::from_be_bytes([raw_in[2], raw_in[3]]) as usize, 4)
        }
        _ => {
            if raw_in.len() < 10 {
                return None;
            }
            let n = u64::from_be_bytes(raw_in[2..10].try_into().ok()?) as usize;
            (n, 10)
        }
    };
    let mask_len = if masked { 4 } else { 0 };
    if raw_in.len() < pos + mask_len + payload_len {
        return None;
    }
    let mask = if masked {
        let m = [raw_in[pos], raw_in[pos + 1], raw_in[pos + 2], raw_in[pos + 3]];
        pos += 4;
        Some(m)
    } else {
        None
    };
    let mut payload: Vec<u8> = raw_in.drain(..pos + payload_len).skip(pos).collect();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    match opcode {
        0x08 => Some(WsDecoded::Close),
        0x09 | 0x0a => Some(WsDecoded::Control),
        _ => Some(WsDecoded::Data(payload)),
    }
}

pub(crate) fn encode_ws_binary(payload: &[u8], masked: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(14 + payload.len());
    out.push(0x82);
    let mask_bit = if masked { 0x80 } else { 0x00 };
    if payload.len() < 126 {
        out.push(mask_bit | payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(mask_bit | 126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(mask_bit | 127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    if masked {
        let mut mask = [0u8; 4];
        let _ = getrandom::fill(&mut mask);
        out.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            out.push(b ^ mask[i & 3]);
        }
    } else {
        out.extend_from_slice(payload);
    }
    out
}

pub(crate) fn compute_ws_accept(key: &str) -> String {
    let mut input = Vec::with_capacity(key.len() + WS_GUID.len());
    input.extend_from_slice(key.as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    STANDARD.encode(sha1_digest(&input))
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdcu32),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
