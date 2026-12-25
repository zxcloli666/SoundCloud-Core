mod wire;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::f32::consts::PI;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;
use serde::{Deserialize, Serialize};

use crate::resample::{TARGET_SAMPLE_RATE, sanitize_sample};

pub use wire::{LOCAL_FP_VERSION, LocalFpError, decode_local_fp, encode_local_fp};

pub const MAX_QUERY_HASHES: usize = 4096;
pub const MAX_INDEX_HASHES: usize = 65_535;

const FFT_SIZE: usize = 1024;
const HOP_SIZE: usize = 256;
const MIN_BIN: usize = 12;
const MAX_BIN: usize = 256;
const BIN_COUNT: usize = MAX_BIN - MIN_BIN;
const PEAK_THRESHOLD: f32 = 0.15;
const THIN_WINDOW: usize = 24;
const PEAKS_PER_BAND: usize = 2;
const MIN_DT: usize = 2;
const MAX_DT: usize = 65;
const MAX_DK: usize = 120;
const OFFSET_UNIT_MS: i32 = 32;

const BANDS: [(usize, usize); 6] = [
    (12, 24),
    (24, 40),
    (40, 64),
    (64, 104),
    (104, 168),
    (168, 256),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalFpMode {
    Index,
    Query,
}

impl LocalFpMode {
    const fn fan_out(self) -> usize {
        match self {
            Self::Index => 3,
            Self::Query => 5,
        }
    }

    const fn max_hashes(self) -> usize {
        match self {
            Self::Index => MAX_INDEX_HASHES,
            Self::Query => MAX_QUERY_HASHES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFpHash {
    pub hash: u32,
    pub offset: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFingerprint {
    pub version: u8,
    pub flags: u8,
    pub duration_ms: u32,
    pub hashes: Vec<LocalFpHash>,
}

#[derive(Debug, Clone, Copy)]
struct Peak {
    t: usize,
    k: usize,
    val: f32,
}

pub fn extract_local_fp(samples_16k: &[f32], mode: LocalFpMode) -> LocalFingerprint {
    let duration_ms =
        ((samples_16k.len() as u64 * 1000) / TARGET_SAMPLE_RATE as u64).min(u32::MAX as u64) as u32;
    if samples_16k.len() < FFT_SIZE {
        return LocalFingerprint {
            version: LOCAL_FP_VERSION,
            flags: 0,
            duration_ms,
            hashes: Vec::new(),
        };
    }

    let spec = compute_log_spectrogram(samples_16k);
    let peaks = select_peaks(&spec);
    let hashes = pair_peaks(&peaks, mode);

    LocalFingerprint {
        version: LOCAL_FP_VERSION,
        flags: 0,
        duration_ms,
        hashes,
    }
}

pub fn match_local_fp(
    query: &LocalFingerprint,
    reference: &LocalFingerprint,
) -> Option<(usize, i32)> {
    let mut index: HashMap<u32, Vec<u16>> = HashMap::with_capacity(reference.hashes.len());
    for entry in &reference.hashes {
        index.entry(entry.hash).or_default().push(entry.offset);
    }

    let mut votes: HashMap<i32, usize> = HashMap::new();
    for entry in &query.hashes {
        if let Some(offsets) = index.get(&entry.hash) {
            for &ref_offset in offsets {
                let delta = ref_offset as i32 - entry.offset as i32;
                *votes.entry(delta).or_insert(0) += 1;
            }
        }
    }

    votes
        .into_iter()
        .max_by(|(da, ca), (db, cb)| ca.cmp(cb).then_with(|| db.cmp(da)))
        .map(|(delta, count)| (count, delta * OFFSET_UNIT_MS))
}

fn compute_log_spectrogram(samples: &[f32]) -> Vec<[f32; BIN_COUNT]> {
    let num_frames = (samples.len() - FFT_SIZE) / HOP_SIZE + 1;
    let window = hann_window();
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
    let mut buf = vec![Complex::new(0.0, 0.0); FFT_SIZE];
    let mut spec = Vec::with_capacity(num_frames);

    for frame in 0..num_frames {
        let start = frame * HOP_SIZE;
        for i in 0..FFT_SIZE {
            let sample = sanitize_sample(samples[start + i]);
            buf[i] = Complex::new(sample * window[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);

        let mut row = [0.0_f32; BIN_COUNT];
        for (slot, bin) in row.iter_mut().zip(&buf[MIN_BIN..MAX_BIN]) {
            let mag = bin.re.hypot(bin.im);
            *slot = (1.0 + mag * 100.0).ln();
        }
        spec.push(row);
    }

    spec
}

fn hann_window() -> [f32; FFT_SIZE] {
    let mut win = [0.0_f32; FFT_SIZE];
    let scale = 2.0 * PI / FFT_SIZE as f32;
    for (n, slot) in win.iter_mut().enumerate() {
        *slot = 0.5 * (1.0 - (scale * n as f32).cos());
    }
    win
}

fn select_peaks(spec: &[[f32; BIN_COUNT]]) -> Vec<Peak> {
    let num_frames = spec.len();
    if num_frames < 5 {
        return Vec::new();
    }

    let num_windows = num_frames.div_ceil(THIN_WINDOW);
    let mut buckets: Vec<[Vec<Peak>; 6]> = (0..num_windows)
        .map(|_| std::array::from_fn(|_| Vec::new()))
        .collect();

    for t in 2..(num_frames - 2) {
        let win_idx = t / THIN_WINDOW;
        for k in 14..(MAX_BIN - 2) {
            let val = spec[t][k - MIN_BIN];
            if val <= PEAK_THRESHOLD {
                continue;
            }
            if !is_local_max(spec, t, k, val) {
                continue;
            }
            if let Some(band) = band_of(k) {
                buckets[win_idx][band].push(Peak { t, k, val });
            }
        }
    }

    let mut kept = Vec::new();
    for window_bands in &mut buckets {
        for band_peaks in window_bands.iter_mut() {
            band_peaks.sort_by(|a, b| {
                b.val
                    .total_cmp(&a.val)
                    .then_with(|| a.t.cmp(&b.t))
                    .then_with(|| a.k.cmp(&b.k))
            });
            kept.extend(band_peaks.iter().take(PEAKS_PER_BAND).copied());
        }
    }

    kept.sort_by(|a, b| a.t.cmp(&b.t).then_with(|| a.k.cmp(&b.k)));
    kept
}

fn is_local_max(spec: &[[f32; BIN_COUNT]], t: usize, k: usize, val: f32) -> bool {
    for (nt, row) in spec.iter().enumerate().take(t + 3).skip(t - 2) {
        for nk in (k - 2)..=(k + 2) {
            if nt == t && nk == k {
                continue;
            }
            if row[nk - MIN_BIN] >= val {
                return false;
            }
        }
    }
    true
}

fn band_of(k: usize) -> Option<usize> {
    BANDS.iter().position(|&(start, end)| k >= start && k < end)
}

fn pair_peaks(peaks: &[Peak], mode: LocalFpMode) -> Vec<LocalFpHash> {
    let fan_out = mode.fan_out();
    let max_hashes = mode.max_hashes();
    let mut hashes = Vec::new();
    let mut candidates = Vec::new();

    for (i, anchor) in peaks.iter().enumerate() {
        candidates.clear();
        for target in &peaks[(i + 1)..] {
            if target.t < anchor.t + MIN_DT {
                continue;
            }
            let dt = target.t - anchor.t;
            if dt > MAX_DT {
                break;
            }
            let dk = target.k.abs_diff(anchor.k);
            if dk <= MAX_DK {
                candidates.push((target.t, dk, target.k));
            }
        }
        candidates.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let offset = (anchor.t / 2).min(u16::MAX as usize) as u16;
        for &(t2, _, k2) in candidates.iter().take(fan_out) {
            let dt = t2 - anchor.t;
            let hash = (((anchor.k - MIN_BIN) as u32) << 14)
                | (((k2 - MIN_BIN) as u32) << 6)
                | ((dt - MIN_DT) as u32);
            hashes.push(LocalFpHash { hash, offset });
            if hashes.len() >= max_hashes {
                return hashes;
            }
        }
    }

    hashes
}
