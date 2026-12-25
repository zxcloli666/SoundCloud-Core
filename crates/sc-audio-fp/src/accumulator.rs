use crate::level::{LevelFrame, LevelMeter};
use crate::local::{LocalFpMode, encode_local_fp, extract_local_fp};
use crate::resample::{Resampler, TARGET_SAMPLE_RATE, downmix_f32, downmix_i16};
use crate::shazam::ShazamGenerator;

pub const DEFAULT_MAX_SECONDS: u32 = 16;
const QUIET_RMS_FLOOR: f32 = 1e-4;
const QUIET_RMS_THRESHOLD: f32 = 0.14;
const TARGET_SHAZAM_RMS: f32 = 0.28;
const MAX_SHAZAM_PEAK: f32 = 0.95;
const MAX_SHAZAM_GAIN: f32 = 32.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureProbe {
    pub duration_ms: u32,
    pub shazam_uri: Option<String>,
    pub local_fp: Option<String>,
}

pub struct CaptureAccumulator {
    max_samples: usize,
    resampler: Option<Resampler>,
    scratch_16k: Vec<f32>,
    samples_16k: Vec<f32>,
    shazam: ShazamGenerator,
    meter: LevelMeter,
}

impl Default for CaptureAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureAccumulator {
    pub fn new() -> Self {
        Self::with_max_seconds(DEFAULT_MAX_SECONDS)
    }

    pub fn with_max_seconds(max_seconds: u32) -> Self {
        let secs = max_seconds.clamp(1, 30);
        let max_samples = secs as usize * TARGET_SAMPLE_RATE as usize;
        Self {
            max_samples,
            resampler: None,
            scratch_16k: Vec::new(),
            samples_16k: Vec::with_capacity(max_samples.min(TARGET_SAMPLE_RATE as usize * 12)),
            shazam: ShazamGenerator::new(secs),
            meter: LevelMeter::new(),
        }
    }

    pub fn push_f32(&mut self, samples: &[f32], sample_rate: u32, channels: u16) -> LevelFrame {
        if samples.is_empty() || sample_rate == 0 {
            return self.meter.current();
        }
        let mono = downmix_f32(samples, channels);
        self.push_mono(&mono, sample_rate)
    }

    pub fn push_i16(&mut self, samples: &[i16], sample_rate: u32, channels: u16) -> LevelFrame {
        if samples.is_empty() || sample_rate == 0 {
            return self.meter.current();
        }
        let mono = downmix_i16(samples, channels);
        self.push_mono(&mono, sample_rate)
    }

    pub fn level(&self) -> LevelFrame {
        self.meter.current()
    }

    pub fn elapsed_ms(&self) -> u32 {
        ((self.samples_16k.len() as u64 * 1000) / TARGET_SAMPLE_RATE as u64).min(u32::MAX as u64)
            as u32
    }

    pub fn samples_16k(&self) -> &[f32] {
        &self.samples_16k
    }

    pub fn build_probe(&self) -> CaptureProbe {
        let duration_ms = self.elapsed_ms();
        let shazam_sig = self.build_shazam_signature();
        let shazam_uri = if shazam_sig.total_peaks() > 0 {
            Some(shazam_sig.to_uri())
        } else {
            None
        };
        let local = extract_local_fp(&self.samples_16k, LocalFpMode::Query);
        let local_fp = if !local.hashes.is_empty() {
            Some(encode_local_fp(&local))
        } else {
            None
        };
        CaptureProbe {
            duration_ms,
            shazam_uri,
            local_fp,
        }
    }

    fn build_shazam_signature(&self) -> crate::shazam::ShazamSignature {
        let Some(gain) = quiet_shazam_gain(&self.samples_16k) else {
            return self.shazam.signature();
        };
        let secs = (self.max_samples / TARGET_SAMPLE_RATE as usize).max(1) as u32;
        let mut boosted = ShazamGenerator::new(secs);
        let scaled: Vec<f32> = self
            .samples_16k
            .iter()
            .map(|&s| (s * gain).clamp(-1.0, 1.0))
            .collect();
        boosted.feed_f32(&scaled);
        boosted.signature()
    }

    pub fn reset(&mut self) {
        self.resampler = None;
        self.scratch_16k.clear();
        self.samples_16k.clear();
        self.shazam.reset();
        self.meter.reset();
    }

    fn push_mono(&mut self, mono: &[f32], sample_rate: u32) -> LevelFrame {
        self.scratch_16k.clear();
        if sample_rate == TARGET_SAMPLE_RATE {
            self.scratch_16k.extend_from_slice(mono);
        } else {
            let needs_new = self
                .resampler
                .as_ref()
                .is_none_or(|r| r.from_rate() != sample_rate);
            if needs_new {
                self.resampler = Some(Resampler::new(sample_rate, TARGET_SAMPLE_RATE));
            }
            if let Some(resampler) = &mut self.resampler {
                resampler.push(mono, &mut self.scratch_16k);
            }
        }

        if self.scratch_16k.is_empty() {
            return self.meter.current();
        }

        let level = self.meter.push(&self.scratch_16k);
        let room = self.max_samples.saturating_sub(self.samples_16k.len());
        if room > 0 {
            let take = self.scratch_16k.len().min(room);
            let slice = &self.scratch_16k[..take];
            self.samples_16k.extend_from_slice(slice);
            self.shazam.feed_f32(slice);
        }
        level
    }
}

fn quiet_shazam_gain(samples: &[f32]) -> Option<f32> {
    if samples.is_empty() {
        return None;
    }
    let mut sum_sq = 0.0_f64;
    let mut peak = 0.0_f32;
    for &s in samples {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
        sum_sq += f64::from(s) * f64::from(s);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    if rms < QUIET_RMS_FLOOR || rms >= QUIET_RMS_THRESHOLD || peak < QUIET_RMS_FLOOR {
        return None;
    }
    let gain = (TARGET_SHAZAM_RMS / rms)
        .min(MAX_SHAZAM_PEAK / peak)
        .clamp(1.0, MAX_SHAZAM_GAIN);
    (gain > 1.05).then_some(gain)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::local::decode_local_fp;
    use crate::shazam::decode_shazam_uri;

    #[test]
    fn accumulator_ingests_48k_stereo_and_builds_both_probes() {
        let mut acc = CaptureAccumulator::new();
        let sr = 48_000u32;
        let frames = sr as usize * 4;
        let mut stereo = Vec::with_capacity(frames * 2);
        let chords = [
            [320.0_f32, 740.0, 1750.0, 3900.0],
            [440.0, 990.0, 2350.0, 4450.0],
            [370.0, 830.0, 1980.0, 4150.0],
            [495.0, 1180.0, 2800.0, 4850.0],
        ];
        for i in 0..frames {
            let chord = chords[(i / 16_000) % chords.len()];
            let env = (PI * ((i % 16_000) as f32 / 16_000.0)).sin().powf(0.5);
            let t = i as f32 / sr as f32;
            let sample: f32 = chord
                .iter()
                .map(|&f| (2.0 * PI * f * t).sin() * 0.22)
                .sum::<f32>()
                * env;
            stereo.push(sample);
            stereo.push(sample);
        }

        for chunk in stereo.chunks(960 * 2) {
            let level = acc.push_f32(chunk, sr, 2);
            assert!(level.rms.is_finite());
        }

        assert!(acc.elapsed_ms() >= 3_900);
        let probe = acc.build_probe();
        let shazam_uri = probe.shazam_uri.as_deref().expect("shazam_uri");
        let local_fp = probe.local_fp.as_deref().expect("local_fp");

        let decoded_shazam = decode_shazam_uri(shazam_uri).unwrap();
        assert!(decoded_shazam.total_peaks() > 5);

        let decoded_local = decode_local_fp(local_fp).unwrap();
        assert!(!decoded_local.hashes.is_empty());
    }

    #[test]
    fn accumulator_boosts_quiet_audio_for_shazam_peaks() {
        let mut acc = CaptureAccumulator::new();
        let sr = 16_000u32;
        let frames = sr as usize * 5;
        let chords = [
            [320.0_f32, 740.0, 1750.0, 3900.0],
            [440.0, 990.0, 2350.0, 4450.0],
            [370.0, 830.0, 1980.0, 4150.0],
        ];
        let mut quiet = Vec::with_capacity(frames);
        for i in 0..frames {
            let chord = chords[(i / 6_000) % chords.len()];
            let env = (PI * ((i % 6_000) as f32 / 6_000.0)).sin().powf(0.5);
            let t = i as f32 / sr as f32;
            let sample: f32 = chord
                .iter()
                .map(|&f| (2.0 * PI * f * t).sin() * 0.00025)
                .sum::<f32>()
                * env;
            quiet.push(sample);
        }

        acc.push_f32(&quiet, sr, 1);
        let gain = quiet_shazam_gain(acc.samples_16k()).expect("quiet audio boosted");
        assert!(gain >= 30.0);
        let probe = acc.build_probe();
        let shazam_uri = probe.shazam_uri.as_deref().expect("boosted shazam_uri");
        let decoded = decode_shazam_uri(shazam_uri).unwrap();
        assert!(decoded.total_peaks() > 10);
    }
}
