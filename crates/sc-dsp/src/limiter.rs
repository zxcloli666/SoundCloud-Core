const CEILING: f32 = 1.0;
const LOOKAHEAD_SECS: f32 = 0.0015;
const HOLD_SECS: f32 = 0.015;
const RELEASE_SECS: f32 = 0.15;
const SNAP: f32 = 1e-3;

pub struct LookaheadLimiter {
    channels: usize,
    sample_rate: u32,
    window: usize,
    frames: Vec<f32>,
    needed: Vec<f32>,
    smoothed: Vec<f32>,
    out: Vec<f32>,
    slot: usize,
    quiet: usize,
    settled: usize,
    gain: f32,
    last_applied_gain: f32,
    hold: usize,
    hold_frames: usize,
    release: f32,
    primed: bool,
}

impl LookaheadLimiter {
    pub fn new(channels: usize, rate: u32) -> Self {
        let channels = channels.max(1);
        let rate = rate.max(1);
        let window = (LOOKAHEAD_SECS * rate as f32) as usize + 1;
        Self {
            channels,
            sample_rate: rate,
            window,
            frames: vec![0.0; window * channels],
            needed: vec![1.0; window],
            smoothed: vec![1.0; window],
            out: vec![0.0; channels],
            slot: 0,
            quiet: window,
            settled: window,
            gain: 1.0,
            last_applied_gain: 1.0,
            hold: 0,
            hold_frames: (HOLD_SECS * rate as f32) as usize,
            release: 1.0 - (-1.0 / (RELEASE_SECS * rate as f32)).exp(),
            primed: false,
        }
    }

    pub fn lookahead_secs(&self) -> f64 {
        (self.window.saturating_sub(1)) as f64 / f64::from(self.sample_rate)
    }

    pub fn gain_reduction_db(&self) -> f32 {
        if self.last_applied_gain >= 0.9999 {
            0.0
        } else {
            20.0 * self.last_applied_gain.max(1e-6).log10()
        }
    }

    pub fn reset(&mut self) {
        self.frames.fill(0.0);
        self.needed.fill(1.0);
        self.smoothed.fill(1.0);
        self.out.fill(0.0);
        self.slot = 0;
        self.quiet = self.window;
        self.settled = self.window;
        self.gain = 1.0;
        self.last_applied_gain = 1.0;
        self.hold = 0;
        self.primed = false;
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if self.channels == 0 || samples.is_empty() {
            return;
        }
        for frame in samples.chunks_exact_mut(self.channels) {
            self.step_frame(frame);
            frame.copy_from_slice(&self.out);
        }
    }

    pub fn advance(&mut self, source: &mut impl Iterator<Item = f32>) {
        if !self.primed {
            self.primed = true;
            for _ in 1..self.window {
                self.step_iter(source);
            }
        }
        self.step_iter(source);
    }

    pub fn sample(&self, channel: usize) -> f32 {
        self.out[channel]
    }

    fn step_iter(&mut self, source: &mut impl Iterator<Item = f32>) {
        let start = self.slot * self.channels;
        let mut peak = 0.0f32;
        for sample in &mut self.frames[start..start + self.channels] {
            let raw = source.next().unwrap_or(0.0);
            let clean = if raw.is_finite() { raw } else { 0.0 };
            *sample = clean;
            peak = peak.max(clean.abs());
        }
        self.finish_step(peak);
    }

    fn step_frame(&mut self, input: &[f32]) {
        let start = self.slot * self.channels;
        let mut peak = 0.0f32;
        for (dst, &src) in self.frames[start..start + self.channels]
            .iter_mut()
            .zip(input.iter())
        {
            let clean = if src.is_finite() { src } else { 0.0 };
            *dst = clean;
            peak = peak.max(clean.abs());
        }
        self.finish_step(peak);
    }

    fn finish_step(&mut self, peak: f32) {
        let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
        self.needed[self.slot] = needed;
        self.quiet = if needed < 1.0 {
            0
        } else {
            self.quiet.saturating_add(1)
        };

        let held = if self.quiet >= self.window {
            1.0
        } else {
            self.needed.iter().copied().fold(1.0, f32::min)
        };
        self.follow(held);
        self.smoothed[self.slot] = self.gain;
        self.settled = if self.gain < 1.0 {
            0
        } else {
            self.settled.saturating_add(1)
        };

        let gain = if self.settled >= self.window {
            1.0
        } else {
            let sum: f64 = self.smoothed.iter().map(|&g| f64::from(g)).sum();
            (sum / self.window as f64) as f32
        };
        self.last_applied_gain = gain;

        self.slot = (self.slot + 1) % self.window;
        let oldest = self.slot * self.channels;
        for (out, &sample) in self.out.iter_mut().zip(&self.frames[oldest..]) {
            *out = sample * gain;
        }
    }

    fn follow(&mut self, held: f32) {
        if held < self.gain {
            self.gain = held;
            self.hold = self.hold_frames;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.gain += (held - self.gain) * self.release;
            if held - self.gain < SNAP {
                self.gain = held;
            }
        }
    }
}
