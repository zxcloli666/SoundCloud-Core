use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::{FrequencyBand, FrequencyPeak, ShazamSignature};

pub const SHAZAM_URI_PREFIX: &str = "data:audio/vnd.shazam.sig;base64,";

pub(crate) const HEADER_SIZE: usize = 48;
pub(crate) const MAGIC1: u32 = 0xCAFE_2580;
pub(crate) const MAGIC2: u32 = 0x9411_9C00;
const ROOT_TAG: u32 = 0x4000_0000;
const BAND_TAG_BASE: u32 = 0x6003_0040;
const FIXED_VALUE: u32 = (15 << 19) + 0x40000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShazamError {
    #[error("missing shazam data URI prefix")]
    InvalidUriPrefix,
    #[error("invalid base64 payload")]
    InvalidBase64,
    #[error("signature buffer is truncated")]
    Truncated,
    #[error("invalid signature header magic")]
    InvalidMagic,
    #[error("signature crc32 mismatch")]
    CrcMismatch,
    #[error("invalid signature length")]
    InvalidLength,
    #[error("unsupported sample rate id {0}")]
    UnsupportedSampleRate(u32),
    #[error("invalid band chunk tag {0:#x}")]
    InvalidBandTag(u32),
}

pub fn encode_shazam_uri(sig: &ShazamSignature) -> String {
    let binary = encode_shazam_binary(sig);
    let mut uri = String::with_capacity(SHAZAM_URI_PREFIX.len() + binary.len() * 4 / 3 + 4);
    uri.push_str(SHAZAM_URI_PREFIX);
    STANDARD.encode_string(&binary, &mut uri);
    uri
}

pub fn decode_shazam_uri(uri: &str) -> Result<ShazamSignature, ShazamError> {
    let encoded = uri
        .trim()
        .strip_prefix(SHAZAM_URI_PREFIX)
        .ok_or(ShazamError::InvalidUriPrefix)?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| ShazamError::InvalidBase64)?;
    decode_shazam_binary(&bytes)
}

pub fn encode_shazam_binary(sig: &ShazamSignature) -> Vec<u8> {
    let mut contents = Vec::new();
    for (&band, peaks) in &sig.bands {
        if peaks.is_empty() {
            continue;
        }
        let mut peaks_buf = Vec::with_capacity(peaks.len() * 5);
        let mut pass = 0u32;
        for peak in peaks {
            let diff = peak.fft_pass_number.saturating_sub(pass);
            if diff >= 255 {
                peaks_buf.push(0xFF);
                peaks_buf.extend_from_slice(&peak.fft_pass_number.to_le_bytes());
                pass = peak.fft_pass_number;
            }
            let step = peak.fft_pass_number.saturating_sub(pass) as u8;
            peaks_buf.push(step);
            peaks_buf.extend_from_slice(&peak.peak_magnitude.to_le_bytes());
            peaks_buf.extend_from_slice(&peak.corrected_peak_frequency_bin.to_le_bytes());
            pass = peak.fft_pass_number;
        }

        let tag = BAND_TAG_BASE + band as u32;
        contents.extend_from_slice(&tag.to_le_bytes());
        contents.extend_from_slice(&(peaks_buf.len() as u32).to_le_bytes());
        contents.extend_from_slice(&peaks_buf);
        let pad = (4 - (peaks_buf.len() % 4)) % 4;
        contents.extend(std::iter::repeat_n(0u8, pad));
    }

    let size_minus_header = (contents.len() + 8) as u32;
    let sample_rate_id = sample_rate_to_id(sig.sample_rate_hz);
    let shifted_sample_rate_id = sample_rate_id << 27;
    let divided = (sig.sample_rate_hz as f32 * 0.24) as u32;
    let number_samples_plus = sig.number_samples.saturating_add(divided);

    let mut out = Vec::with_capacity(HEADER_SIZE + 8 + contents.len());
    out.extend_from_slice(&MAGIC1.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&size_minus_header.to_le_bytes());
    out.extend_from_slice(&MAGIC2.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&shifted_sample_rate_id.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&number_samples_plus.to_le_bytes());
    out.extend_from_slice(&FIXED_VALUE.to_le_bytes());
    out.extend_from_slice(&ROOT_TAG.to_le_bytes());
    out.extend_from_slice(&size_minus_header.to_le_bytes());
    out.extend_from_slice(&contents);

    let crc = crc32fast::hash(&out[8..]);
    out[4..8].copy_from_slice(&crc.to_le_bytes());
    out
}

pub fn decode_shazam_binary(bytes: &[u8]) -> Result<ShazamSignature, ShazamError> {
    if bytes.len() < HEADER_SIZE + 8 {
        return Err(ShazamError::Truncated);
    }
    let magic1 = read_u32(bytes, 0)?;
    if magic1 != MAGIC1 {
        return Err(ShazamError::InvalidMagic);
    }
    let expected_crc = read_u32(bytes, 4)?;
    let actual_crc = crc32fast::hash(&bytes[8..]);
    if expected_crc != actual_crc {
        return Err(ShazamError::CrcMismatch);
    }
    let size_minus_header = read_u32(bytes, 8)? as usize;
    if bytes.len() != HEADER_SIZE + size_minus_header {
        return Err(ShazamError::InvalidLength);
    }
    let magic2 = read_u32(bytes, 12)?;
    if magic2 != MAGIC2 && magic2 != 0 {
        return Err(ShazamError::InvalidMagic);
    }

    let sample_rate_id = read_u32(bytes, 28)? >> 27;
    let sample_rate_hz = id_to_sample_rate(sample_rate_id)?;
    let number_samples_plus = read_u32(bytes, 40)?;
    let divided = (sample_rate_hz as f32 * 0.24) as u32;
    let number_samples = number_samples_plus.saturating_sub(divided);

    let root_tag = read_u32(bytes, HEADER_SIZE)?;
    if root_tag != ROOT_TAG {
        return Err(ShazamError::InvalidMagic);
    }
    let root_len = read_u32(bytes, HEADER_SIZE + 4)? as usize;
    if root_len != size_minus_header {
        return Err(ShazamError::InvalidLength);
    }
    let contents_start = HEADER_SIZE + 8;
    let contents_end = bytes.len();

    let mut bands = BTreeMap::new();
    let mut cursor = contents_start;
    while cursor < contents_end {
        if cursor + 8 > contents_end {
            return Err(ShazamError::Truncated);
        }
        let tag = read_u32(bytes, cursor)?;
        let len = read_u32(bytes, cursor + 4)? as usize;
        cursor += 8;
        let band_id = tag
            .checked_sub(BAND_TAG_BASE)
            .ok_or(ShazamError::InvalidBandTag(tag))?;
        let band = FrequencyBand::from_id(band_id).ok_or(ShazamError::InvalidBandTag(tag))?;
        let chunk_end = cursor.checked_add(len).ok_or(ShazamError::Truncated)?;
        if chunk_end > contents_end {
            return Err(ShazamError::Truncated);
        }
        let peaks = decode_band_peaks(&bytes[cursor..chunk_end])?;
        bands.insert(band, peaks);
        let pad = (4 - (len % 4)) % 4;
        cursor = chunk_end.saturating_add(pad);
    }

    Ok(ShazamSignature {
        sample_rate_hz,
        number_samples,
        bands,
    })
}

fn decode_band_peaks(chunk: &[u8]) -> Result<Vec<FrequencyPeak>, ShazamError> {
    let mut peaks = Vec::new();
    let mut pos = 0;
    let mut pass = 0u32;
    while pos < chunk.len() {
        let delta = chunk[pos];
        pos += 1;
        if delta == 0xFF {
            if pos + 4 > chunk.len() {
                return Err(ShazamError::Truncated);
            }
            pass = u32::from_le_bytes([chunk[pos], chunk[pos + 1], chunk[pos + 2], chunk[pos + 3]]);
            pos += 4;
            continue;
        }
        if pos + 4 > chunk.len() {
            return Err(ShazamError::Truncated);
        }
        pass = pass.saturating_add(delta as u32);
        let peak_magnitude = u16::from_le_bytes([chunk[pos], chunk[pos + 1]]);
        let corrected_peak_frequency_bin = u16::from_le_bytes([chunk[pos + 2], chunk[pos + 3]]);
        pos += 4;
        peaks.push(FrequencyPeak {
            fft_pass_number: pass,
            peak_magnitude,
            corrected_peak_frequency_bin,
        });
    }
    Ok(peaks)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ShazamError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(ShazamError::Truncated)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn sample_rate_to_id(hz: u32) -> u32 {
    match hz {
        8_000 => 1,
        11_025 => 2,
        16_000 => 3,
        32_000 => 4,
        44_100 => 5,
        48_000 => 6,
        _ => 3,
    }
}

fn id_to_sample_rate(id: u32) -> Result<u32, ShazamError> {
    match id {
        1 => Ok(8_000),
        2 => Ok(11_025),
        3 => Ok(16_000),
        4 => Ok(32_000),
        5 => Ok(44_100),
        6 => Ok(48_000),
        other => Err(ShazamError::UnsupportedSampleRate(other)),
    }
}
