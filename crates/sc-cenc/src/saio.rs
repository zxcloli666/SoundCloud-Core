use crate::box_io::{fullbox_flags, read_be_u16, read_be_u32, read_be_u64};
use crate::crypto::Subsample;
use crate::error::{CencError, Result};
use crate::senc::{SampleAux, checked_advance, subsamples_match_sizes};

#[derive(Debug, Clone)]
pub struct SaizInfo {
    pub default_size: u8,
    pub sample_count: u32,
    pub sizes: Vec<u8>,
}

impl SaizInfo {
    pub fn size_for(&self, index: usize) -> Option<u8> {
        if self.default_size != 0 {
            Some(self.default_size)
        } else {
            self.sizes.get(index).copied()
        }
    }
}

pub fn parse_saiz(payload: &[u8]) -> Result<SaizInfo> {
    let (_version, flags) = fullbox_flags(payload)?;
    let mut cursor = 4usize;
    if flags & 0x000001 != 0 {
        cursor = checked_advance(cursor, 8, payload.len(), "truncated saiz")?;
    }
    checked_advance(cursor, 5, payload.len(), "truncated saiz")?;
    let default_size = payload[cursor];
    cursor = checked_advance(cursor, 1, payload.len(), "truncated saiz")?;
    let sample_count = read_be_u32(payload, cursor)?;
    cursor = checked_advance(cursor, 4, payload.len(), "truncated saiz")?;
    let sizes = if default_size == 0 {
        let count = sample_count as usize;
        let end = checked_advance(cursor, count, payload.len(), "truncated saiz table")?;
        payload[cursor..end].to_vec()
    } else {
        Vec::new()
    };
    Ok(SaizInfo {
        default_size,
        sample_count,
        sizes,
    })
}

pub fn parse_saio(payload: &[u8]) -> Result<Vec<u64>> {
    let (version, flags) = fullbox_flags(payload)?;
    let mut cursor = 4usize;
    if flags & 0x000001 != 0 {
        cursor = checked_advance(cursor, 8, payload.len(), "truncated saio")?;
    }
    let count = read_be_u32(payload, cursor)? as usize;
    cursor = checked_advance(cursor, 4, payload.len(), "truncated saio")?;
    let entry_size = if version == 0 { 4usize } else { 8usize };
    let remaining = payload
        .len()
        .checked_sub(cursor)
        .ok_or(CencError::InvalidBox("truncated saio"))?;
    let max_entries = remaining / entry_size;
    if count > max_entries {
        return Err(CencError::InvalidBox("truncated saio entries"));
    }
    let mut offsets = Vec::with_capacity(count.min(max_entries));
    for _ in 0..count {
        if version == 0 {
            offsets.push(u64::from(read_be_u32(payload, cursor)?));
        } else {
            offsets.push(read_be_u64(payload, cursor)?);
        }
        cursor = checked_advance(cursor, entry_size, payload.len(), "truncated saio entries")?;
    }
    Ok(offsets)
}

pub fn parse_aux_from_saio(
    data: &[u8],
    base_offset: u64,
    saiz: &SaizInfo,
    saio: &[u64],
    iv_size: Option<u8>,
    sample_sizes: &[u32],
) -> Result<Vec<SampleAux>> {
    let count = saiz.sample_count as usize;
    if saio.len() != 1 && saio.len() != count {
        return Err(CencError::InvalidBox("saio entry count mismatch"));
    }
    if count == 0 {
        return Ok(Vec::new());
    }

    if let Some(sz) = iv_size {
        return parse_aux_with_iv(data, base_offset, saiz, saio, sz);
    }

    if matches!(saiz.default_size, 8 | 16) {
        return parse_aux_with_iv(data, base_offset, saiz, saio, saiz.default_size);
    }
    if saiz.default_size == 0 {
        for candidate in [8u8, 16u8] {
            if saiz.sizes.iter().all(|&s| s == candidate) {
                return parse_aux_with_iv(data, base_offset, saiz, saio, candidate);
            }
        }
    }

    for candidate in [8u8, 16u8, 0u8] {
        if let Ok(entries) = parse_aux_with_iv(data, base_offset, saiz, saio, candidate)
            && subsamples_match_sizes(&entries, sample_sizes)
        {
            return Ok(entries);
        }
    }
    Err(CencError::InvalidBox("cannot determine saio iv size"))
}

fn parse_aux_with_iv(
    data: &[u8],
    base_offset: u64,
    saiz: &SaizInfo,
    saio: &[u64],
    iv_size: u8,
) -> Result<Vec<SampleAux>> {
    let count = saiz.sample_count as usize;
    let first_off = *saio.first().ok_or(CencError::InvalidBox("empty saio"))?;
    let mut cursor = add_u64_offset(base_offset, first_off)?;

    let max_entries = if saio.len() == count {
        saio.len()
    } else if saiz.default_size == 0 {
        saiz.sizes.len()
    } else {
        data.len()
            .saturating_sub(cursor)
            .checked_div(saiz.default_size as usize)
            .unwrap_or(0)
    };
    if count > max_entries {
        return Err(CencError::SegmentTruncated);
    }

    let iv_len = iv_size as usize;
    let mut out = Vec::with_capacity(count.min(max_entries));
    for i in 0..count {
        if saio.len() == count {
            cursor = add_u64_offset(base_offset, saio[i])?;
        }
        let aux_len = saiz
            .size_for(i)
            .ok_or(CencError::InvalidBox("saiz index"))? as usize;
        let end = cursor
            .checked_add(aux_len)
            .ok_or(CencError::SegmentTruncated)?;
        if end > data.len() {
            return Err(CencError::SegmentTruncated);
        }
        let slice = &data[cursor..end];
        cursor = end;
        out.push(parse_aux_entry(slice, iv_len)?);
    }
    Ok(out)
}

fn parse_aux_entry(slice: &[u8], iv_len: usize) -> Result<SampleAux> {
    if slice.len() < iv_len {
        return Err(CencError::InvalidBox("saiz entry smaller than iv"));
    }
    let iv = slice[..iv_len].to_vec();
    let subsamples = if slice.len() > iv_len {
        let sub_count = read_be_u16(slice, iv_len)? as usize;
        let mut pos = checked_advance(iv_len, 2, slice.len(), "truncated saio subsamples")?;
        let needed = sub_count
            .checked_mul(6)
            .ok_or(CencError::InvalidBox("subsample count overflow"))?;
        let end_pos = checked_advance(pos, needed, slice.len(), "truncated saio subsamples")?;
        if end_pos != slice.len() {
            return Err(CencError::InvalidBox("trailing bytes in saio entry"));
        }
        let mut subs = Vec::with_capacity(sub_count);
        for _ in 0..sub_count {
            let clear_bytes = read_be_u16(slice, pos)?;
            let enc_off = pos
                .checked_add(2)
                .ok_or(CencError::InvalidBox("saio overflow"))?;
            let encrypted_bytes = read_be_u32(slice, enc_off)?;
            pos = checked_advance(pos, 6, slice.len(), "truncated saio subsamples")?;
            subs.push(Subsample {
                clear_bytes,
                encrypted_bytes,
            });
        }
        Some(subs)
    } else {
        None
    };
    Ok(SampleAux { iv, subsamples })
}

fn add_u64_offset(base: u64, rel: u64) -> Result<usize> {
    let sum = base
        .checked_add(rel)
        .ok_or(CencError::InvalidBox("saio offset overflow"))?;
    usize::try_from(sum).map_err(|_| CencError::InvalidBox("saio offset overflow"))
}
