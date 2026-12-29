use crate::box_io::{fullbox_flags, read_be_u16, read_be_u32};
use crate::crypto::Subsample;
use crate::error::{CencError, Result};
use crate::saio::SaizInfo;

#[derive(Debug, Clone)]
pub struct SampleAux {
    pub iv: Vec<u8>,
    pub subsamples: Option<Vec<Subsample>>,
}

pub fn checked_advance(
    cursor: usize,
    delta: usize,
    limit: usize,
    msg: &'static str,
) -> Result<usize> {
    let next = cursor
        .checked_add(delta)
        .ok_or(CencError::InvalidBox(msg))?;
    if next > limit {
        return Err(CencError::InvalidBox(msg));
    }
    Ok(next)
}

pub fn parse_senc(
    payload: &[u8],
    iv_size: Option<u8>,
    saiz: Option<&SaizInfo>,
    sample_sizes: &[u32],
) -> Result<Vec<SampleAux>> {
    let (_version, flags) = fullbox_flags(payload)?;
    let sample_count = read_be_u32(payload, 4)? as usize;
    let use_subsamples = (flags & 0x000002) != 0;
    let body = payload
        .get(8..)
        .ok_or(CencError::InvalidBox("truncated senc"))?;

    if let Some(sz) = iv_size {
        return parse_senc_entries(body, sample_count, sz, use_subsamples, sample_sizes.len());
    }

    if !use_subsamples {
        if sample_count == 0 {
            return Ok(Vec::new());
        }
        if let Some(info) = saiz
            && matches!(info.default_size, 8 | 16)
            && sample_count.checked_mul(info.default_size as usize) == Some(body.len())
        {
            return parse_senc_entries(
                body,
                sample_count,
                info.default_size,
                false,
                sample_sizes.len(),
            );
        }
        for candidate in [8u8, 16u8, 0u8] {
            if sample_count.checked_mul(candidate as usize) == Some(body.len()) {
                return parse_senc_entries(
                    body,
                    sample_count,
                    candidate,
                    false,
                    sample_sizes.len(),
                );
            }
        }
        return Err(CencError::InvalidBox("cannot determine senc iv size"));
    }

    for candidate in [8u8, 16u8, 0u8] {
        if let Ok(entries) =
            parse_senc_entries(body, sample_count, candidate, true, sample_sizes.len())
            && subsamples_match_sizes(&entries, sample_sizes)
        {
            return Ok(entries);
        }
    }
    Err(CencError::InvalidBox("invalid senc subsample layout"))
}

fn parse_senc_entries(
    body: &[u8],
    sample_count: usize,
    iv_size: u8,
    use_subsamples: bool,
    max_empty_entries: usize,
) -> Result<Vec<SampleAux>> {
    let iv_len = iv_size as usize;
    let min_entry = if use_subsamples {
        iv_len
            .checked_add(2)
            .ok_or(CencError::InvalidBox("senc entry size overflow"))?
    } else {
        iv_len
    };
    let max_entries = body
        .len()
        .checked_div(min_entry)
        .unwrap_or(max_empty_entries);
    if sample_count > max_entries {
        return Err(CencError::InvalidBox("truncated senc"));
    }

    let mut cursor = 0usize;
    let mut out = Vec::with_capacity(sample_count.min(max_entries));
    for _ in 0..sample_count {
        let iv_end = checked_advance(cursor, iv_len, body.len(), "truncated senc iv")?;
        let iv = body[cursor..iv_end].to_vec();
        cursor = iv_end;

        let subsamples = if use_subsamples {
            let sub_count = read_be_u16(body, cursor)? as usize;
            cursor = checked_advance(cursor, 2, body.len(), "truncated senc subsamples")?;
            let needed = sub_count
                .checked_mul(6)
                .ok_or(CencError::InvalidBox("subsample count overflow"))?;
            checked_advance(cursor, needed, body.len(), "truncated senc subsamples")?;
            let mut subs = Vec::with_capacity(sub_count);
            for _ in 0..sub_count {
                let clear_bytes = read_be_u16(body, cursor)?;
                let enc_off = cursor
                    .checked_add(2)
                    .ok_or(CencError::InvalidBox("senc overflow"))?;
                let encrypted_bytes = read_be_u32(body, enc_off)?;
                cursor = checked_advance(cursor, 6, body.len(), "truncated senc subsamples")?;
                subs.push(Subsample {
                    clear_bytes,
                    encrypted_bytes,
                });
            }
            Some(subs)
        } else {
            None
        };
        out.push(SampleAux { iv, subsamples });
    }

    if cursor != body.len() {
        return Err(CencError::InvalidBox("trailing bytes in senc"));
    }
    Ok(out)
}

pub fn subsamples_match_sizes(entries: &[SampleAux], sample_sizes: &[u32]) -> bool {
    if entries.len() != sample_sizes.len() {
        return false;
    }
    for (entry, &expected) in entries.iter().zip(sample_sizes) {
        if let Some(subs) = &entry.subsamples {
            let sum: u64 = subs
                .iter()
                .map(|s| u64::from(s.clear_bytes) + u64::from(s.encrypted_bytes))
                .sum();
            if sum != u64::from(expected) {
                return false;
            }
        }
    }
    true
}
