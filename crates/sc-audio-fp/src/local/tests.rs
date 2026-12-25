use std::f32::consts::PI;

use super::*;

fn synth_multi_tone(seconds: f32) -> Vec<f32> {
    let total = (seconds * TARGET_SAMPLE_RATE as f32) as usize;
    let mut out = vec![0.0_f32; total];
    let sr = TARGET_SAMPLE_RATE as f32;
    let step_samples = 4_000;
    let chord_freqs: [[f32; 4]; 8] = [
        [261.63, 523.25, 1046.5, 2200.0],
        [329.63, 659.25, 1318.5, 2600.0],
        [392.00, 783.99, 1568.0, 3100.0],
        [440.00, 880.00, 1760.0, 3400.0],
        [293.66, 587.33, 1174.7, 2400.0],
        [349.23, 698.46, 1396.9, 2850.0],
        [493.88, 987.77, 1975.5, 3700.0],
        [311.13, 622.25, 1244.5, 2950.0],
    ];

    for (i, slot) in out.iter_mut().enumerate() {
        let seg = (i / step_samples) % chord_freqs.len();
        let local_pos = (i % step_samples) as f32 / step_samples as f32;
        let env = (PI * local_pos).sin().powf(0.4);
        let t = i as f32 / sr;
        let mut s = 0.0_f32;
        for &freq in &chord_freqs[seg] {
            s += (2.0 * PI * freq * t).sin() * 0.22;
        }
        *slot = (s * env).clamp(-1.0, 1.0);
    }
    out
}

#[test]
fn deterministic_extraction_and_wire_round_trip() {
    let audio = synth_multi_tone(6.0);
    let fp_a = extract_local_fp(&audio, LocalFpMode::Query);
    let fp_b = extract_local_fp(&audio, LocalFpMode::Query);

    assert_eq!(fp_a, fp_b);
    assert_eq!(fp_a.version, LOCAL_FP_VERSION);
    assert_eq!(fp_a.flags, 0);
    assert_eq!(fp_a.duration_ms, 6_000);
    assert!(fp_a.hashes.len() > 50, "hashes={}", fp_a.hashes.len());
    assert!(fp_a.hashes.len() <= MAX_QUERY_HASHES);

    let encoded = encode_local_fp(&fp_a);
    let decoded = decode_local_fp(&encoded).unwrap();
    assert_eq!(decoded, fp_a);
}

#[test]
fn silence_produces_empty_hashes() {
    let silent = vec![0.0_f32; 32_000];
    let fp = extract_local_fp(&silent, LocalFpMode::Query);
    assert!(fp.hashes.is_empty());
    assert_eq!(fp.duration_ms, 2_000);

    let encoded = encode_local_fp(&fp);
    let decoded = decode_local_fp(&encoded).unwrap();
    assert_eq!(decoded, fp);
}

#[test]
fn offset_shift_invariance_matches_exact_middle_slice() {
    let full = synth_multi_tone(15.0);
    let ref_fp = extract_local_fp(&full, LocalFpMode::Index);
    assert!(ref_fp.hashes.len() > 100);

    let slice_start_sec = 4.0_f32;
    let slice_len_sec = 5.0_f32;
    let start_sample = (slice_start_sec * TARGET_SAMPLE_RATE as f32) as usize;
    let end_sample = start_sample + (slice_len_sec * TARGET_SAMPLE_RATE as f32) as usize;
    let query_fp = extract_local_fp(&full[start_sample..end_sample], LocalFpMode::Query);
    assert!(query_fp.hashes.len() > 30);

    let (votes, offset_ms) = match_local_fp(&query_fp, &ref_fp).expect("slice must match");
    assert!(votes >= 20, "expected strong match votes, got {votes}");
    assert!(
        (offset_ms - 4_000).abs() <= 64,
        "expected ~4000ms offset, got {offset_ms}ms"
    );
}

#[test]
fn decode_rejects_corrupt_payloads() {
    assert_eq!(
        decode_local_fp("!!!not-base64!!!"),
        Err(LocalFpError::InvalidBase64)
    );
    let short = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [1u8, 0, 0]);
    assert_eq!(decode_local_fp(&short), Err(LocalFpError::Truncated));

    let bad_ver = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        [2u8, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(
        decode_local_fp(&bad_ver),
        Err(LocalFpError::UnsupportedVersion(2))
    );

    let bad_len = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        [1u8, 0, 0, 0, 0, 0, 1, 0, 0, 0],
    );
    assert_eq!(decode_local_fp(&bad_len), Err(LocalFpError::LengthMismatch));
}
