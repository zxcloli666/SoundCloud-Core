use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::resample::{TARGET_SAMPLE_RATE, sanitize_sample};

use super::{FrequencyBand, FrequencyPeak, ShazamSignature};

const FFT_SIZE: usize = 2048;
const HOP_SIZE: usize = 128;
const SPECTRUM_BINS: usize = FFT_SIZE / 2 + 1;
const FFT_RING_SIZE: usize = 256;
const SPREAD_RING_SIZE: usize = 256;
const MIN_PEAK_POWER: f32 = 1.0 / 64.0;
const POWER_DIVISOR: f32 = (1 << 17) as f32;
const MIN_POWER_FLOOR: f32 = 1e-10;
const HZ_PER_SUBBIN: f32 = TARGET_SAMPLE_RATE as f32 / (2.0 * 1024.0 * 64.0);
const SPREAD_BACK_OFFSETS: [usize; 3] = [2, 4, 7];
const FREQ_NEIGHBOR_OFFSETS: [isize; 8] = [-10, -7, -4, -3, 1, 2, 5, 8];
const TIME_NEIGHBOR_LOOKBACKS: [usize; 14] =
    [53, 45, 91, 84, 77, 70, 63, 56, 42, 35, 28, 21, 14, 7];

pub struct ShazamGenerator {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; FFT_SIZE],
    fft_buf: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    ring_pcm: [i16; FFT_SIZE],
    ring_pos: usize,
    pending: Vec<i16>,
    fft_outputs: Vec<[f32; SPECTRUM_BINS]>,
    fft_pos: usize,
    spread_ffts: Vec<[f32; SPECTRUM_BINS]>,
    spread_pos: usize,
    ffts_written: usize,
    samples_processed: u32,
    max_samples: u32,
    bands: BTreeMap<FrequencyBand, Vec<FrequencyPeak>>,
}

impl ShazamGenerator {
    pub fn new(max_seconds: u32) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();
        Self {
            fft,
            window: hanning_2048(),
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            fft_scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            ring_pcm: [0; FFT_SIZE],
            ring_pos: 0,
            pending: Vec::with_capacity(HOP_SIZE * 2),
            fft_outputs: vec![[0.0; SPECTRUM_BINS]; FFT_RING_SIZE],
            fft_pos: 0,
            spread_ffts: vec![[0.0; SPECTRUM_BINS]; SPREAD_RING_SIZE],
            spread_pos: 0,
            ffts_written: 0,
            samples_processed: 0,
            max_samples: max_seconds.saturating_mul(TARGET_SAMPLE_RATE),
            bands: BTreeMap::new(),
        }
    }

    pub fn feed_i16(&mut self, samples: &[i16]) {
        if samples.is_empty() || self.samples_processed >= self.max_samples {
            return;
        }
        let remaining = (self.max_samples - self.samples_processed) as usize;
        let pending_room = remaining.saturating_sub(self.pending.len());
        if pending_room == 0 {
            return;
        }
        let take = samples.len().min(pending_room);
        self.pending.extend_from_slice(&samples[..take]);
        self.drain_chunks();
    }

    pub fn feed_f32(&mut self, samples: &[f32]) {
        if samples.is_empty() || self.samples_processed >= self.max_samples {
            return;
        }
        let remaining = (self.max_samples - self.samples_processed) as usize;
        let pending_room = remaining.saturating_sub(self.pending.len());
        if pending_room == 0 {
            return;
        }
        let take = samples.len().min(pending_room);
        self.pending.extend(
            samples[..take]
                .iter()
                .map(|&s| (sanitize_sample(s) * 32_767.0).round() as i16),
        );
        self.drain_chunks();
    }

    pub fn samples_processed(&self) -> u32 {
        self.samples_processed
    }

    pub fn signature(&self) -> ShazamSignature {
        ShazamSignature {
            sample_rate_hz: TARGET_SAMPLE_RATE,
            number_samples: self.samples_processed,
            bands: self.bands.clone(),
        }
    }

    pub fn reset(&mut self) {
        self.ring_pcm.fill(0);
        self.ring_pos = 0;
        self.pending.clear();
        for row in &mut self.fft_outputs {
            row.fill(0.0);
        }
        self.fft_pos = 0;
        for row in &mut self.spread_ffts {
            row.fill(0.0);
        }
        self.spread_pos = 0;
        self.ffts_written = 0;
        self.samples_processed = 0;
        self.bands.clear();
    }

    fn drain_chunks(&mut self) {
        let mut offset = 0;
        let mut chunk = [0i16; HOP_SIZE];
        while offset + HOP_SIZE <= self.pending.len() {
            chunk.copy_from_slice(&self.pending[offset..offset + HOP_SIZE]);
            self.process_hop(&chunk);
            offset += HOP_SIZE;
        }
        if offset > 0 {
            self.pending.drain(..offset);
        }
    }

    fn process_hop(&mut self, chunk: &[i16]) {
        self.ring_pcm[self.ring_pos..self.ring_pos + HOP_SIZE].copy_from_slice(chunk);
        self.ring_pos = (self.ring_pos + HOP_SIZE) % FFT_SIZE;
        self.samples_processed = self.samples_processed.saturating_add(HOP_SIZE as u32);

        let tail = FFT_SIZE - self.ring_pos;
        for i in 0..tail {
            let sample = self.ring_pcm[self.ring_pos + i] as f32;
            self.fft_buf[i] = Complex::new(sample * self.window[i], 0.0);
        }
        for i in 0..self.ring_pos {
            let sample = self.ring_pcm[i] as f32;
            self.fft_buf[tail + i] = Complex::new(sample * self.window[tail + i], 0.0);
        }

        self.fft
            .process_with_scratch(&mut self.fft_buf, &mut self.fft_scratch);

        let out_row = &mut self.fft_outputs[self.fft_pos];
        for (slot, bin) in out_row.iter_mut().zip(&self.fft_buf[..SPECTRUM_BINS]) {
            let power = (bin.re * bin.re + bin.im * bin.im) / POWER_DIVISOR;
            *slot = power.max(MIN_POWER_FLOOR);
        }

        let mut spread = *out_row;
        for pos in 0..=1022 {
            spread[pos] = spread[pos].max(spread[pos + 1]).max(spread[pos + 2]);
        }

        self.fft_pos = (self.fft_pos + 1) % FFT_RING_SIZE;
        self.spread_ffts[self.spread_pos] = spread;
        self.spread_pos = (self.spread_pos + 1) % SPREAD_RING_SIZE;
        self.ffts_written += 1;

        for back in SPREAD_BACK_OFFSETS {
            let idx = (self.spread_pos + SPREAD_RING_SIZE - back) % SPREAD_RING_SIZE;
            let target = &mut self.spread_ffts[idx];
            for (dst, &src) in target.iter_mut().zip(&spread) {
                if src > *dst {
                    *dst = src;
                }
            }
        }

        if self.ffts_written >= 46 {
            self.detect_peaks();
        }
    }

    fn detect_peaks(&mut self) {
        let fft_idx = (self.fft_pos + FFT_RING_SIZE - 46) % FFT_RING_SIZE;
        let spread_49_idx = (self.spread_pos + SPREAD_RING_SIZE - 49) % SPREAD_RING_SIZE;
        let fft_minus_46 = &self.fft_outputs[fft_idx];
        let fft_minus_49 = &self.spread_ffts[spread_49_idx];
        let fft_pass_number = (self.ffts_written - 46) as u32;

        for bin in 10..1015 {
            let power = fft_minus_46[bin];
            if power < MIN_PEAK_POWER || power < fft_minus_49[bin - 1] {
                continue;
            }
            let mut max_neighbor = 0.0_f32;
            for offset in FREQ_NEIGHBOR_OFFSETS {
                let idx = (bin as isize + offset) as usize;
                max_neighbor = max_neighbor.max(fft_minus_49[idx]);
            }
            if power <= max_neighbor {
                continue;
            }
            for back in TIME_NEIGHBOR_LOOKBACKS {
                let idx = (self.spread_pos + SPREAD_RING_SIZE - back) % SPREAD_RING_SIZE;
                max_neighbor = max_neighbor.max(self.spread_ffts[idx][bin - 1]);
            }
            if power <= max_neighbor {
                continue;
            }

            let mag = to_shazam_mag(power);
            let mag_before = to_shazam_mag(fft_minus_46[bin - 1]);
            let mag_after = to_shazam_mag(fft_minus_46[bin + 1]);
            let var1 = mag * 2.0 - mag_before - mag_after;
            if var1 <= 0.0 {
                continue;
            }
            let var2 = (mag_after - mag_before) * 32.0 / var1;
            let corrected = bin as i32 * 64 + var2 as i32;
            if !(0..=u16::MAX as i32).contains(&corrected) {
                continue;
            }
            let corrected_bin = corrected as u16;
            let hz = corrected_bin as f32 * HZ_PER_SUBBIN;
            if let Some(band) = FrequencyBand::from_hz(hz) {
                let peak_magnitude = mag.clamp(0.0, u16::MAX as f32) as u16;
                self.bands.entry(band).or_default().push(FrequencyPeak {
                    fft_pass_number,
                    peak_magnitude,
                    corrected_peak_frequency_bin: corrected_bin,
                });
            }
        }
    }
}

fn to_shazam_mag(power: f32) -> f32 {
    power.ln().max(MIN_PEAK_POWER) * 1477.3 + 6144.0
}

fn hanning_2048() -> [f32; FFT_SIZE] {
    let mut win = [0.0_f32; FFT_SIZE];
    let denom = (FFT_SIZE + 1) as f32;
    for (n, slot) in win.iter_mut().enumerate() {
        *slot = 0.5 * (1.0 - (2.0 * PI * (n + 1) as f32 / denom).cos());
    }
    win
}
