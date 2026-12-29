use std::ops::Range;

use crate::box_io::{BoxHeader, BoxIter};
use crate::crypto::{decrypt_cbcs_cbc, decrypt_cenc_ctr};
use crate::error::{CencError, Result};
use crate::init::{Scheme, TrackEncryption, rewrite_init_segment};
use crate::saio::{parse_aux_from_saio, parse_saio, parse_saiz};
use crate::senc::{SampleAux, parse_senc};
use crate::track_run::{Tfhd, Trun, parse_tfhd, parse_trun};

pub fn decrypt_cenc_segment(segment: &[u8], key: &[u8; 16]) -> Result<Vec<u8>> {
    if segment.is_empty() {
        return Err(CencError::InvalidBox("empty segment"));
    }
    let has_moov = BoxIter::full(segment)
        .collect::<Result<Vec<_>>>()?
        .iter()
        .any(|b| b.kind == *b"moov");

    if has_moov {
        let (mut out, enc) = rewrite_init_segment(segment)?;
        decrypt_moof_segments(&mut out, key, enc.as_ref())?;
        Ok(out)
    } else {
        let mut out = segment.to_vec();
        decrypt_moof_segments(&mut out, key, None)?;
        Ok(out)
    }
}

pub fn decrypt_moof_segments(
    data: &mut [u8],
    key: &[u8; 16],
    enc: Option<&TrackEncryption>,
) -> Result<()> {
    let boxes: Vec<BoxHeader> = BoxIter::full(data).collect::<Result<Vec<_>>>()?;
    let mut found_moof = false;

    for (idx, header) in boxes.iter().enumerate() {
        if header.kind != *b"moof" {
            continue;
        }
        found_moof = true;
        let mdat = boxes[idx + 1..]
            .iter()
            .take_while(|b| b.kind != *b"moof")
            .find(|b| b.kind == *b"mdat")
            .copied();
        decrypt_moof(data, *header, mdat, key, enc)?;
    }

    if !found_moof {
        return Err(CencError::MissingBox("moof"));
    }
    Ok(())
}

fn decrypt_moof(
    data: &mut [u8],
    moof: BoxHeader,
    mdat: Option<BoxHeader>,
    key: &[u8; 16],
    enc: Option<&TrackEncryption>,
) -> Result<()> {
    let children: Vec<BoxHeader> =
        BoxIter::new(data, moof.payload_range()).collect::<Result<_>>()?;
    for child in children {
        if child.kind == *b"traf" {
            decrypt_traf(data, moof, child, mdat, key, enc)?;
        }
    }
    Ok(())
}

fn decrypt_traf(
    data: &mut [u8],
    moof: BoxHeader,
    traf: BoxHeader,
    mdat: Option<BoxHeader>,
    key: &[u8; 16],
    enc: Option<&TrackEncryption>,
) -> Result<()> {
    let mut tfhd = Tfhd {
        base_data_offset: None,
        default_sample_size: None,
    };
    let mut truns = Vec::new();
    let mut senc_header = None;
    let mut saiz = None;
    let mut saio = None;
    let mut clear_meta_boxes = Vec::new();

    for item in BoxIter::new(data, traf.payload_range()) {
        let child = item?;
        match &child.kind {
            b"tfhd" => tfhd = parse_tfhd(child.payload(data))?,
            b"trun" => truns.push(child),
            b"senc" => {
                senc_header = Some(child);
                clear_meta_boxes.push(child.start);
            }
            b"saiz" => {
                saiz = Some(parse_saiz(child.payload(data))?);
                clear_meta_boxes.push(child.start);
            }
            b"saio" => {
                saio = Some(parse_saio(child.payload(data))?);
                clear_meta_boxes.push(child.start);
            }
            _ => {}
        }
    }

    let mdat_range = mdat.map(|m| m.payload_range());
    let max_data_len = mdat_range.as_ref().map_or(0, Range::len);
    let parsed_truns: Vec<Trun> = truns
        .into_iter()
        .map(|h| parse_trun(h.payload(data), tfhd.default_sample_size, max_data_len))
        .collect::<Result<_>>()?;

    let base_offset = tfhd.base_data_offset.unwrap_or(moof.start as u64);
    let layout = collect_sample_ranges(data.len(), base_offset, mdat_range, &parsed_truns)?;

    let scheme = enc.map_or(Scheme::Cenc, |e| e.scheme);
    let iv_size = enc.map(|e| e.per_sample_iv_size);
    let constant_iv = enc.and_then(|e| e.constant_iv.as_deref());
    let (crypt_blocks, skip_blocks) =
        enc.map_or((0, 0), |e| (e.crypt_byte_block, e.skip_byte_block));

    let samples_aux: Vec<SampleAux> = if let Some(senc) = senc_header {
        parse_senc(senc.payload(data), iv_size, saiz.as_ref(), &layout.sizes)?
    } else if let (Some(sz_info), Some(offsets)) = (saiz.as_ref(), saio.as_deref()) {
        parse_aux_from_saio(data, base_offset, sz_info, offsets, iv_size, &layout.sizes)?
    } else if let Some(civ) = constant_iv {
        layout
            .sizes
            .iter()
            .map(|_| SampleAux {
                iv: civ.to_vec(),
                subsamples: None,
            })
            .collect()
    } else {
        return Ok(());
    };

    if samples_aux.len() != layout.ranges.len() {
        return Err(CencError::InvalidEncryptionInfo(
            "senc sample count does not match trun",
        ));
    }

    for ((start, end), aux) in layout.ranges.into_iter().zip(samples_aux.iter()) {
        let iv: &[u8] = if aux.iv.is_empty() {
            constant_iv.ok_or(CencError::InvalidEncryptionInfo("missing sample iv"))?
        } else {
            &aux.iv
        };
        let slice = &mut data[start..end];
        let subs = aux.subsamples.as_deref();
        match scheme {
            Scheme::Cenc => decrypt_cenc_ctr(key, iv, slice, subs)?,
            Scheme::Cbcs => decrypt_cbcs_cbc(key, iv, slice, crypt_blocks, skip_blocks, subs)?,
        }
    }

    for box_start in clear_meta_boxes {
        if let Some(tag) = box_start
            .checked_add(4)
            .and_then(|s| s.checked_add(4).map(|e| s..e))
            .and_then(|r| data.get_mut(r))
        {
            tag.copy_from_slice(b"free");
        }
    }
    Ok(())
}

struct SampleLayout {
    ranges: Vec<(usize, usize)>,
    sizes: Vec<u32>,
}

fn add_signed_offset(base: u64, rel: i32) -> Result<usize> {
    let abs = if rel >= 0 {
        base.checked_add(rel as u64)
    } else {
        base.checked_sub(u64::from(rel.unsigned_abs()))
    }
    .ok_or(CencError::InvalidBox("trun data_offset overflow"))?;
    usize::try_from(abs).map_err(|_| CencError::InvalidBox("trun data_offset overflow"))
}

fn collect_sample_ranges(
    total_len: usize,
    base_offset: u64,
    mdat_range: Option<Range<usize>>,
    truns: &[Trun],
) -> Result<SampleLayout> {
    let mut ranges = Vec::new();
    let mut sizes = Vec::new();
    let mut cursor: Option<usize> = None;

    for trun in truns {
        if trun.sample_sizes.is_empty() {
            continue;
        }
        let mdat = mdat_range.as_ref().ok_or(CencError::MissingBox("mdat"))?;
        let start = if let Some(rel) = trun.data_offset {
            add_signed_offset(base_offset, rel)?
        } else if let Some(prev) = cursor {
            prev
        } else {
            mdat.start
        };

        let mut pos = start;
        for &size in &trun.sample_sizes {
            let end = pos
                .checked_add(size as usize)
                .ok_or(CencError::SegmentTruncated)?;
            if pos < mdat.start || end > mdat.end || end > total_len {
                return Err(CencError::InvalidBox("sample range outside mdat"));
            }
            ranges.push((pos, end));
            sizes.push(size);
            pos = end;
        }
        cursor = Some(pos);
    }
    Ok(SampleLayout { ranges, sizes })
}
