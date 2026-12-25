use std::f32::consts::PI;

use super::wire::{HEADER_SIZE, MAGIC1, MAGIC2};
use super::*;
use crate::resample::TARGET_SAMPLE_RATE;

fn synth_music_like(seconds: f32) -> Vec<i16> {
    let total = (seconds * TARGET_SAMPLE_RATE as f32) as usize;
    let sr = TARGET_SAMPLE_RATE as f32;
    let freqs: [[f32; 4]; 6] = [
        [330.0, 740.0, 1850.0, 4100.0],
        [415.0, 980.0, 2300.0, 4600.0],
        [293.0, 622.0, 1650.0, 3800.0],
        [466.0, 1175.0, 2790.0, 4900.0],
        [370.0, 880.0, 2100.0, 4350.0],
        [494.0, 1318.0, 3100.0, 5100.0],
    ];
    let step = 6_400;
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let seg = (i / step) % freqs.len();
        let phase = (i % step) as f32 / step as f32;
        let env = (PI * phase).sin().powf(0.5);
        let t = i as f32 / sr;
        let mut s = 0.0_f32;
        for &f in &freqs[seg] {
            s += (2.0 * PI * f * t).sin() * 0.2;
        }
        out.push((s * env * 28_000.0).clamp(-32_767.0, 32_767.0) as i16);
    }
    out
}

#[test]
fn generates_valid_shazam_signature_header_crc_and_round_trip() {
    let pcm = synth_music_like(5.0);
    let mut generator = ShazamGenerator::new(12);
    for chunk in pcm.chunks(512) {
        generator.feed_i16(chunk);
    }

    let sig = generator.signature();
    assert_eq!(sig.sample_rate_hz, TARGET_SAMPLE_RATE);
    assert_eq!(sig.sample_ms(), 5_000);
    assert!(sig.total_peaks() > 10, "peaks={}", sig.total_peaks());

    let binary = sig.to_binary();
    assert!(binary.len() > HEADER_SIZE + 8);
    assert_eq!(
        u32::from_le_bytes([binary[0], binary[1], binary[2], binary[3]]),
        MAGIC1
    );
    assert_eq!(
        u32::from_le_bytes([binary[12], binary[13], binary[14], binary[15]]),
        MAGIC2
    );

    let stored_crc = u32::from_le_bytes([binary[4], binary[5], binary[6], binary[7]]);
    assert_eq!(stored_crc, crc32fast::hash(&binary[8..]));

    let shifted_sr = u32::from_le_bytes([binary[28], binary[29], binary[30], binary[31]]);
    assert_eq!(shifted_sr >> 27, 3);

    let uri = sig.to_uri();
    assert!(uri.starts_with(SHAZAM_URI_PREFIX));

    let decoded = decode_shazam_uri(&uri).unwrap();
    assert_eq!(decoded, sig);
}

#[test]
fn handles_large_pass_delta_escape_in_round_trip() {
    let mut sig = ShazamSignature::empty_16k();
    sig.number_samples = 160_000;
    sig.bands.insert(
        FrequencyBand::Band520_1450,
        vec![
            FrequencyPeak {
                fft_pass_number: 12,
                peak_magnitude: 20_000,
                corrected_peak_frequency_bin: 6_000,
            },
            FrequencyPeak {
                fft_pass_number: 420,
                peak_magnitude: 24_500,
                corrected_peak_frequency_bin: 7_200,
            },
            FrequencyPeak {
                fft_pass_number: 425,
                peak_magnitude: 19_000,
                corrected_peak_frequency_bin: 7_150,
            },
        ],
    );

    let encoded = encode_shazam_binary(&sig);
    let decoded = decode_shazam_binary(&encoded).unwrap();
    assert_eq!(decoded, sig);
}

#[test]
fn rejects_corrupted_crc_and_magic() {
    let pcm = synth_music_like(3.0);
    let mut generator = ShazamGenerator::new(12);
    generator.feed_i16(&pcm);
    let mut raw = generator.signature().to_binary();

    let mut bad_crc = raw.clone();
    bad_crc[4] ^= 0xFF;
    assert_eq!(
        decode_shazam_binary(&bad_crc),
        Err(ShazamError::CrcMismatch)
    );

    raw[0] ^= 0x01;
    assert_eq!(decode_shazam_binary(&raw), Err(ShazamError::InvalidMagic));
    assert_eq!(
        decode_shazam_uri("data:text/plain;base64,AAAA"),
        Err(ShazamError::InvalidUriPrefix)
    );
}
