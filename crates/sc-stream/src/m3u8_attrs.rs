use url::Url;

use crate::error::{Result, StreamError};

pub fn parse_hex_iv(raw: &str) -> Result<[u8; 16]> {
    let hex = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    if hex.is_empty() || !hex.is_ascii() || hex.len() > 32 {
        return Err(StreamError::Playlist("invalid IV length".into()));
    }
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StreamError::Playlist("invalid IV hex".into()));
    }
    let padded = format!("{hex:0>32}");
    let mut out = [0u8; 16];
    for (idx, chunk) in padded.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(chunk)
            .map_err(|_| StreamError::Playlist("invalid IV utf8".into()))?;
        out[idx] = u8::from_str_radix(s, 16)
            .map_err(|_| StreamError::Playlist("invalid IV hex".into()))?;
    }
    Ok(out)
}

pub fn resolve_url(base: &Url, raw: &str) -> Result<String> {
    base.join(raw)
        .map(|u| u.to_string())
        .map_err(|err| StreamError::Playlist(format!("bad uri {raw}: {err}")))
}

pub fn parse_attrs(input: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] == b',' || bytes[i].is_ascii_whitespace()) {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key = input[key_start..i].trim();
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let slice = &input[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            slice
        } else {
            let val_start = i;
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            input[val_start..i].trim()
        };
        out.push((key, val));
    }
    out
}

pub fn find_attr<'a>(attrs: &[(&'a str, &'a str)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find_map(|&(k, v)| k.eq_ignore_ascii_case(name).then_some(v))
}
