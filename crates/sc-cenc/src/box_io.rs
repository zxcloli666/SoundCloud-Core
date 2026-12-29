use std::ops::Range;

use crate::error::{CencError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxHeader {
    pub kind: [u8; 4],
    pub start: usize,
    pub header_len: usize,
    pub end: usize,
}

impl BoxHeader {
    pub fn payload<'a>(&self, data: &'a [u8]) -> &'a [u8] {
        &data[self.start + self.header_len..self.end]
    }

    pub fn payload_range(&self) -> Range<usize> {
        (self.start + self.header_len)..self.end
    }
}

pub fn parse_header(data: &[u8], offset: usize, limit: usize) -> Result<BoxHeader> {
    if limit > data.len() {
        return Err(CencError::InvalidBox("box limit exceeds buffer"));
    }
    let min_end = offset
        .checked_add(8)
        .ok_or(CencError::InvalidBox("box header offset overflow"))?;
    if min_end > limit {
        return Err(CencError::InvalidBox("truncated box header"));
    }
    let size32 = read_be_u32(data, offset)?;
    let kind: [u8; 4] = data[offset + 4..min_end].try_into().unwrap();
    let (header_len, end) = match size32 {
        0 => (8usize, limit),
        1 => {
            let ext_end = offset
                .checked_add(16)
                .ok_or(CencError::InvalidBox("64-bit box header overflow"))?;
            if ext_end > limit {
                return Err(CencError::InvalidBox("truncated 64-bit box header"));
            }
            let size64 = read_be_u64(data, min_end)?;
            if size64 < 16 {
                return Err(CencError::InvalidBox("64-bit box size smaller than header"));
            }
            let size =
                usize::try_from(size64).map_err(|_| CencError::InvalidBox("box size overflow"))?;
            let end = offset
                .checked_add(size)
                .ok_or(CencError::InvalidBox("box end overflow"))?;
            if end > limit {
                return Err(CencError::InvalidBox("64-bit box exceeds parent"));
            }
            (16usize, end)
        }
        n if n >= 8 => {
            let end = offset
                .checked_add(n as usize)
                .ok_or(CencError::InvalidBox("box end overflow"))?;
            if end > limit {
                return Err(CencError::InvalidBox("box exceeds parent"));
            }
            (8usize, end)
        }
        _ => return Err(CencError::InvalidBox("box size smaller than header")),
    };
    Ok(BoxHeader {
        kind,
        start: offset,
        header_len,
        end,
    })
}

pub struct BoxIter<'a> {
    data: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> BoxIter<'a> {
    pub fn new(data: &'a [u8], range: Range<usize>) -> Self {
        Self {
            data,
            pos: range.start,
            end: range.end,
        }
    }

    pub fn full(data: &'a [u8]) -> Self {
        Self::new(data, 0..data.len())
    }
}

impl Iterator for BoxIter<'_> {
    type Item = Result<BoxHeader>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.end {
            return None;
        }
        match parse_header(self.data, self.pos, self.end) {
            Ok(header) => {
                self.pos = header.end;
                Some(Ok(header))
            }
            Err(err) => {
                self.pos = self.end;
                Some(Err(err))
            }
        }
    }
}

pub fn write_box(out: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) {
    let total = (payload.len() as u64).saturating_add(8);
    if let Ok(size32) = u32::try_from(total) {
        out.extend_from_slice(&size32.to_be_bytes());
        out.extend_from_slice(&kind);
    } else {
        let size64 = (payload.len() as u64).saturating_add(16);
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(&kind);
        out.extend_from_slice(&size64.to_be_bytes());
    }
    out.extend_from_slice(payload);
}

pub fn read_be_u16(data: &[u8], offset: usize) -> Result<u16> {
    let end = offset
        .checked_add(2)
        .ok_or(CencError::InvalidBox("offset overflow reading u16"))?;
    let bytes: [u8; 2] = data
        .get(offset..end)
        .ok_or(CencError::InvalidBox("unexpected eof reading u16"))?
        .try_into()
        .unwrap();
    Ok(u16::from_be_bytes(bytes))
}

pub fn read_be_u32(data: &[u8], offset: usize) -> Result<u32> {
    let end = offset
        .checked_add(4)
        .ok_or(CencError::InvalidBox("offset overflow reading u32"))?;
    let bytes: [u8; 4] = data
        .get(offset..end)
        .ok_or(CencError::InvalidBox("unexpected eof reading u32"))?
        .try_into()
        .unwrap();
    Ok(u32::from_be_bytes(bytes))
}

pub fn read_be_i32(data: &[u8], offset: usize) -> Result<i32> {
    let end = offset
        .checked_add(4)
        .ok_or(CencError::InvalidBox("offset overflow reading i32"))?;
    let bytes: [u8; 4] = data
        .get(offset..end)
        .ok_or(CencError::InvalidBox("unexpected eof reading i32"))?
        .try_into()
        .unwrap();
    Ok(i32::from_be_bytes(bytes))
}

pub fn read_be_u64(data: &[u8], offset: usize) -> Result<u64> {
    let end = offset
        .checked_add(8)
        .ok_or(CencError::InvalidBox("offset overflow reading u64"))?;
    let bytes: [u8; 8] = data
        .get(offset..end)
        .ok_or(CencError::InvalidBox("unexpected eof reading u64"))?
        .try_into()
        .unwrap();
    Ok(u64::from_be_bytes(bytes))
}

pub fn fullbox_flags(payload: &[u8]) -> Result<(u8, u32)> {
    if payload.len() < 4 {
        return Err(CencError::InvalidBox("truncated fullbox header"));
    }
    let version = payload[0];
    let flags = u32::from_be_bytes([0, payload[1], payload[2], payload[3]]);
    Ok((version, flags))
}
