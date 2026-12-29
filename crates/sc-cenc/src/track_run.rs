use crate::box_io::{fullbox_flags, read_be_i32, read_be_u32, read_be_u64};
use crate::error::{CencError, Result};

pub struct Tfhd {
    pub base_data_offset: Option<u64>,
    pub default_sample_size: Option<u32>,
}

pub struct Trun {
    pub data_offset: Option<i32>,
    pub sample_sizes: Vec<u32>,
}

fn advance(cursor: usize, delta: usize, limit: usize, msg: &'static str) -> Result<usize> {
    let next = cursor
        .checked_add(delta)
        .ok_or(CencError::InvalidBox(msg))?;
    if next > limit {
        return Err(CencError::InvalidBox(msg));
    }
    Ok(next)
}

pub fn parse_tfhd(payload: &[u8]) -> Result<Tfhd> {
    let (_version, flags) = fullbox_flags(payload)?;
    if payload.len() < 8 {
        return Err(CencError::InvalidBox("truncated tfhd"));
    }
    let mut cursor = 8usize;
    let base_data_offset = if flags & 0x000001 != 0 {
        let v = read_be_u64(payload, cursor)?;
        cursor = advance(cursor, 8, payload.len(), "truncated tfhd")?;
        Some(v)
    } else {
        None
    };
    if flags & 0x000002 != 0 {
        cursor = advance(cursor, 4, payload.len(), "truncated tfhd")?;
    }
    if flags & 0x000008 != 0 {
        cursor = advance(cursor, 4, payload.len(), "truncated tfhd")?;
    }
    let default_sample_size = if flags & 0x000010 != 0 {
        Some(read_be_u32(payload, cursor)?)
    } else {
        None
    };
    Ok(Tfhd {
        base_data_offset,
        default_sample_size,
    })
}

pub fn parse_trun(
    payload: &[u8],
    default_sample_size: Option<u32>,
    max_data_len: usize,
) -> Result<Trun> {
    let (_version, flags) = fullbox_flags(payload)?;
    let sample_count = read_be_u32(payload, 4)? as usize;
    let mut cursor = advance(0, 8, payload.len(), "truncated trun")?;
    let data_offset = if flags & 0x000001 != 0 {
        let v = read_be_i32(payload, cursor)?;
        cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
        Some(v)
    } else {
        None
    };
    if flags & 0x000004 != 0 {
        cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
    }

    let has_duration = (flags & 0x000100) != 0;
    let has_size = (flags & 0x000200) != 0;
    let has_flags = (flags & 0x000400) != 0;
    let has_cto = (flags & 0x000800) != 0;
    let entry_bytes = (usize::from(has_duration)
        + usize::from(has_size)
        + usize::from(has_flags)
        + usize::from(has_cto))
        * 4;

    let remaining = payload
        .len()
        .checked_sub(cursor)
        .ok_or(CencError::InvalidBox("truncated trun"))?;

    let max_entries = if let Some(limit) = remaining.checked_div(entry_bytes) {
        limit
    } else {
        match default_sample_size {
            None if sample_count > 0 => {
                return Err(CencError::InvalidBox("missing trun sample size"));
            }
            Some(sz) => max_data_len
                .checked_div(sz as usize)
                .unwrap_or(max_data_len),
            None => max_data_len,
        }
    };
    if sample_count > max_entries {
        return Err(CencError::InvalidBox("truncated trun"));
    }

    let mut sample_sizes = Vec::with_capacity(sample_count.min(max_entries));
    for _ in 0..sample_count {
        if has_duration {
            cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
        }
        let size = if has_size {
            let v = read_be_u32(payload, cursor)?;
            cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
            v
        } else {
            default_sample_size.ok_or(CencError::InvalidBox("missing trun sample size"))?
        };
        if has_flags {
            cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
        }
        if has_cto {
            cursor = advance(cursor, 4, payload.len(), "truncated trun")?;
        }
        sample_sizes.push(size);
    }
    Ok(Trun {
        data_offset,
        sample_sizes,
    })
}
