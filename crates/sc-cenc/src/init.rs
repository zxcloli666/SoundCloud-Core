use crate::box_io::{BoxHeader, BoxIter, fullbox_flags, read_be_u16, write_box};
use crate::error::{CencError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Cenc,
    Cbcs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackEncryption {
    pub scheme: Scheme,
    pub original_format: [u8; 4],
    pub is_protected: bool,
    pub per_sample_iv_size: u8,
    pub kid: [u8; 16],
    pub crypt_byte_block: u8,
    pub skip_byte_block: u8,
    pub constant_iv: Option<Vec<u8>>,
}

pub fn rewrite_init_segment(init_bytes: &[u8]) -> Result<(Vec<u8>, Option<TrackEncryption>)> {
    if init_bytes.is_empty() {
        return Err(CencError::MissingBox("moov"));
    }
    let mut out = Vec::with_capacity(init_bytes.len());
    let mut found_moov = false;
    let mut encryption = None;

    for item in BoxIter::full(init_bytes) {
        let header = item?;
        if header.kind == *b"moov" {
            found_moov = true;
            let payload = rewrite_container(
                init_bytes,
                header,
                &[b"trak", b"mdia", b"minf", b"stbl", b"stsd"],
                &mut encryption,
            )?;
            write_box(&mut out, header.kind, &payload);
        } else {
            out.extend_from_slice(&init_bytes[header.start..header.end]);
        }
    }

    if !found_moov {
        return Err(CencError::MissingBox("moov"));
    }
    Ok((out, encryption))
}

fn rewrite_container(
    data: &[u8],
    header: BoxHeader,
    path: &[&[u8; 4]],
    encryption: &mut Option<TrackEncryption>,
) -> Result<Vec<u8>> {
    let target = path[0];
    let rest = &path[1..];
    let mut out = Vec::with_capacity(header.payload(data).len());

    for item in BoxIter::new(data, header.payload_range()) {
        let child = item?;
        if &child.kind == target {
            let payload = if rest.is_empty() {
                rewrite_stsd(data, child, encryption)?
            } else {
                rewrite_container(data, child, rest, encryption)?
            };
            write_box(&mut out, child.kind, &payload);
        } else {
            out.extend_from_slice(&data[child.start..child.end]);
        }
    }
    Ok(out)
}

fn rewrite_stsd(
    data: &[u8],
    header: BoxHeader,
    encryption: &mut Option<TrackEncryption>,
) -> Result<Vec<u8>> {
    let payload = header.payload(data);
    if payload.len() < 8 {
        return Err(CencError::InvalidBox("truncated stsd"));
    }
    let mut out = Vec::with_capacity(payload.len());
    out.extend_from_slice(&payload[..8]);
    let entries_start = header
        .start
        .checked_add(header.header_len)
        .and_then(|v| v.checked_add(8))
        .ok_or(CencError::InvalidBox("stsd offset overflow"))?;
    if entries_start > header.end {
        return Err(CencError::InvalidBox("truncated stsd"));
    }

    for item in BoxIter::new(data, entries_start..header.end) {
        let entry = item?;
        if entry.kind == *b"enca" {
            let (orig_format, rewritten_payload, enc) = rewrite_enca(data, entry)?;
            if encryption.is_none() {
                *encryption = Some(enc);
            }
            write_box(&mut out, orig_format, &rewritten_payload);
        } else {
            out.extend_from_slice(&data[entry.start..entry.end]);
        }
    }
    Ok(out)
}

fn rewrite_enca(data: &[u8], header: BoxHeader) -> Result<([u8; 4], Vec<u8>, TrackEncryption)> {
    let payload = header.payload(data);
    if payload.len() < 28 {
        return Err(CencError::InvalidBox("truncated audio sample entry"));
    }
    let entry_version = read_be_u16(payload, 8)?;
    let fixed_len = match entry_version {
        0 => 28usize,
        1 => 44usize,
        2 => 64usize,
        _ => {
            return Err(CencError::InvalidBox(
                "unsupported audio sample entry version",
            ));
        }
    };
    if payload.len() < fixed_len {
        return Err(CencError::InvalidBox("truncated audio sample entry header"));
    }

    let mut out = Vec::with_capacity(payload.len());
    out.extend_from_slice(&payload[..fixed_len]);
    let children_start = header
        .start
        .checked_add(header.header_len)
        .and_then(|v| v.checked_add(fixed_len))
        .ok_or(CencError::InvalidBox("enca offset overflow"))?;
    if children_start > header.end {
        return Err(CencError::InvalidBox("truncated audio sample entry header"));
    }
    let mut parsed_sinf = None;

    for item in BoxIter::new(data, children_start..header.end) {
        let child = item?;
        if child.kind == *b"sinf" {
            parsed_sinf = Some(parse_sinf(data, child)?);
        } else {
            out.extend_from_slice(&data[child.start..child.end]);
        }
    }

    let enc = parsed_sinf.ok_or(CencError::MissingBox("sinf"))?;
    Ok((enc.original_format, out, enc))
}

fn parse_sinf(data: &[u8], header: BoxHeader) -> Result<TrackEncryption> {
    let mut original_format = None;
    let mut scheme = None;
    let mut tenc = None;

    for item in BoxIter::new(data, header.payload_range()) {
        let child = item?;
        match &child.kind {
            b"frma" => {
                let p = child.payload(data);
                if p.len() < 4 {
                    return Err(CencError::InvalidBox("truncated frma"));
                }
                original_format = Some(p[..4].try_into().unwrap());
            }
            b"schm" => {
                let p = child.payload(data);
                if p.len() < 12 {
                    return Err(CencError::InvalidBox("truncated schm"));
                }
                let raw: [u8; 4] = p[4..8].try_into().unwrap();
                scheme = Some(match &raw {
                    b"cenc" => Scheme::Cenc,
                    b"cbcs" => Scheme::Cbcs,
                    _ => return Err(CencError::UnsupportedScheme(raw)),
                });
            }
            b"schi" => {
                for inner in BoxIter::new(data, child.payload_range()) {
                    let inner = inner?;
                    if inner.kind == *b"tenc" {
                        tenc = Some(parse_tenc(inner.payload(data))?);
                    }
                }
            }
            _ => {}
        }
    }

    let original_format = original_format.ok_or(CencError::MissingBox("frma"))?;
    let scheme = scheme.ok_or(CencError::MissingBox("schm"))?;
    let mut info = tenc.ok_or(CencError::MissingBox("tenc"))?;
    info.original_format = original_format;
    info.scheme = scheme;
    Ok(info)
}

fn parse_tenc(payload: &[u8]) -> Result<TrackEncryption> {
    let (version, _flags) = fullbox_flags(payload)?;
    if payload.len() < 24 {
        return Err(CencError::InvalidBox("truncated tenc"));
    }
    let (crypt_byte_block, skip_byte_block) = if version >= 1 {
        let pattern = payload[5];
        (pattern >> 4, pattern & 0x0f)
    } else {
        (0, 0)
    };
    let is_protected = payload[6] != 0;
    let per_sample_iv_size = payload[7];
    if !matches!(per_sample_iv_size, 0 | 8 | 16) {
        return Err(CencError::InvalidEncryptionInfo(
            "invalid per_sample_iv_size",
        ));
    }
    let kid: [u8; 16] = payload[8..24].try_into().unwrap();
    let constant_iv = if is_protected && per_sample_iv_size == 0 {
        if payload.len() < 25 {
            return Err(CencError::InvalidBox("truncated tenc constant iv size"));
        }
        let iv_len = payload[24] as usize;
        let iv_end = 25usize
            .checked_add(iv_len)
            .ok_or(CencError::InvalidEncryptionInfo("constant iv overflow"))?;
        if !matches!(iv_len, 8 | 16) || payload.len() < iv_end {
            return Err(CencError::InvalidEncryptionInfo("invalid constant iv"));
        }
        Some(payload[25..iv_end].to_vec())
    } else {
        None
    };

    Ok(TrackEncryption {
        scheme: Scheme::Cenc,
        original_format: *b"mp4a",
        is_protected,
        per_sample_iv_size,
        kid,
        crypt_byte_block,
        skip_byte_block,
        constant_iv,
    })
}
