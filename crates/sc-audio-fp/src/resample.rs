use std::f64::consts::PI;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;

const SINC_BASE_LOBES: f64 = 8.0;
const MAX_SINC_RADIUS: usize = 32;

pub fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

pub fn downmix_f32(samples: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    if ch == 1 {
        return samples.iter().copied().map(sanitize_sample).collect();
    }
    let frames = samples.len() / ch;
    let inv = 1.0 / ch as f32;
    let mut out = Vec::with_capacity(frames);
    for frame in samples.chunks_exact(ch) {
        let sum: f32 = frame.iter().copied().map(sanitize_sample).sum();
        out.push((sum * inv).clamp(-1.0, 1.0));
    }
    out
}

pub fn downmix_i16(samples: &[i16], channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    let scale = 1.0 / 32_768.0_f32;
    if ch == 1 {
        return samples
            .iter()
            .map(|&s| (s as f32 * scale).clamp(-1.0, 1.0))
            .collect();
    }
    let frames = samples.len() / ch;
    let inv = scale / ch as f32;
    let mut out = Vec::with_capacity(frames);
    for frame in samples.chunks_exact(ch) {
        let sum: f32 = frame.iter().map(|&s| s as f32).sum();
        out.push((sum * inv).clamp(-1.0, 1.0));
    }
    out
}

pub fn resample_mono(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if samples.is_empty() || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    let mut resampler = Resampler::new(from_rate, to_rate);
    let expected = ((samples.len() as u64 * to_rate as u64) / from_rate as u64) as usize + 16;
    let mut out = Vec::with_capacity(expected);
    resampler.push(samples, &mut out);
    resampler.flush(&mut out);
    out
}

pub struct Resampler {
    from_rate: u32,
    to_rate: u32,
    step: f64,
    cutoff: f64,
    radius: usize,
    buf: Vec<f32>,
    pos: f64,
}

impl Resampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        let from = from_rate.max(1);
        let to = to_rate.max(1);
        let step = from as f64 / to as f64;
        let cutoff = (to as f64 / from as f64).min(1.0);
        let radius = ((SINC_BASE_LOBES / cutoff).ceil() as usize).clamp(4, MAX_SINC_RADIUS);
        Self {
            from_rate: from,
            to_rate: to,
            step,
            cutoff,
            radius,
            buf: Vec::new(),
            pos: 0.0,
        }
    }

    pub fn from_rate(&self) -> u32 {
        self.from_rate
    }

    pub fn to_rate(&self) -> u32 {
        self.to_rate
    }

    pub fn push(&mut self, mono: &[f32], out: &mut Vec<f32>) {
        if mono.is_empty() {
            return;
        }
        if self.from_rate == self.to_rate {
            out.extend(mono.iter().copied().map(sanitize_sample));
            return;
        }
        self.buf.extend(mono.iter().copied().map(sanitize_sample));
        let limit = self.buf.len().saturating_sub(self.radius + 1) as f64;
        while self.pos < limit {
            out.push(self.sample_at(self.pos));
            self.pos += self.step;
        }
        self.trim_consumed();
    }

    pub fn flush(&mut self, out: &mut Vec<f32>) {
        if self.from_rate == self.to_rate || self.buf.is_empty() {
            self.buf.clear();
            self.pos = 0.0;
            return;
        }
        let end = self.buf.len() as f64;
        while self.pos < end {
            out.push(self.sample_at(self.pos));
            self.pos += self.step;
        }
        self.buf.clear();
        self.pos = 0.0;
    }

    pub fn reset(&mut self) {
        self.buf.clear();
        self.pos = 0.0;
    }

    fn sample_at(&self, pos: f64) -> f32 {
        let center = pos.floor() as isize;
        let radius = self.radius as isize;
        let start = (center - radius + 1).max(0) as usize;
        let end = (center + radius).min(self.buf.len().saturating_sub(1) as isize) as usize;
        let r = self.radius as f64;
        let mut acc = 0.0_f64;
        let mut weight_sum = 0.0_f64;
        for (idx, &sample) in self.buf.iter().enumerate().take(end + 1).skip(start) {
            let x = pos - idx as f64;
            if x.abs() >= r {
                continue;
            }
            let win = 0.5 * (1.0 + (PI * x / r).cos());
            let w = sinc(self.cutoff * x) * win;
            acc += sample as f64 * w;
            weight_sum += w;
        }
        if weight_sum.abs() > 1e-12 {
            (acc / weight_sum).clamp(-1.0, 1.0) as f32
        } else {
            0.0
        }
    }

    fn trim_consumed(&mut self) {
        let drop_count = (self.pos.floor() as usize).saturating_sub(self.radius);
        if drop_count > 0 && drop_count <= self.buf.len() {
            self.buf.drain(..drop_count);
            self.pos -= drop_count as f64;
        }
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = PI * x;
        px.sin() / px
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmixes_stereo_and_i16() {
        let stereo = vec![0.5, -0.5, 1.0, 1.0, f32::NAN, 0.4];
        let mono = downmix_f32(&stereo, 2);
        assert_eq!(mono.len(), 3);
        assert!((mono[0] - 0.0).abs() < 1e-6);
        assert!((mono[1] - 1.0).abs() < 1e-6);
        assert!((mono[2] - 0.2).abs() < 1e-6);

        let pcm = vec![16_384i16, 16_384, -32_768, -32_768];
        let mono_i16 = downmix_i16(&pcm, 2);
        assert_eq!(mono_i16.len(), 2);
        assert!((mono_i16[0] - 0.5).abs() < 1e-4);
        assert!((mono_i16[1] + 1.0).abs() < 1e-4);
    }

    #[test]
    fn streaming_resample_matches_oneshot_48k_to_16k() {
        let len = 48_000;
        let input: Vec<f32> = (0..len)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.8)
            .collect();

        let oneshot = resample_mono(&input, 48_000, TARGET_SAMPLE_RATE);
        assert!((oneshot.len() as isize - 16_000).abs() <= 4);

        let mut streaming = Vec::new();
        let mut resampler = Resampler::new(48_000, TARGET_SAMPLE_RATE);
        for chunk in input.chunks(960) {
            resampler.push(chunk, &mut streaming);
        }
        resampler.flush(&mut streaming);

        assert_eq!(oneshot.len(), streaming.len());
        let max_diff = oneshot
            .iter()
            .zip(streaming.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_diff < 1e-5, "max_diff={max_diff}");
    }
}
