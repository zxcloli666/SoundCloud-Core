pub mod curve;
pub mod preset;

use biquad::{Biquad, DirectForm1};

use crate::types::{EQ_BANDS, EqParams, frames_for_ms};

pub use curve::{band_coefficients, band_gains, resolve_preamp};
pub use preset::{EqFormat, EqImport, decode, import};

const RAMP_MS: f64 = 30.0;
const RAMP_STEP_FRAMES: usize = 32;
const SMOOTHING_MS: f64 = 3.0;
const BYPASS_BELOW: f64 = 1e-4;

pub fn auto_preamp(gains: &[f64]) -> f64 {
    curve::resolve_preamp(&curve::band_gains(gains), None)
}

pub fn export(gains: &[f64], preamp: Option<f64>, format: EqFormat) -> String {
    let gains = curve::band_gains(gains);
    preset::export(&gains, curve::resolve_preamp(&gains, preamp), format)
}

#[derive(Clone, Copy, PartialEq)]
struct Curve {
    gains: [f64; EQ_BANDS],
    preamp: f64,
}

impl Curve {
    fn from_params(params: EqParams) -> Self {
        Self {
            gains: params.gains.map(|g| if g.is_finite() { g } else { 0.0 }),
            preamp: if params.preamp.is_finite() {
                params.preamp
            } else {
                0.0
            },
        }
    }

    fn toward(self, to: Curve, position: f64) -> Curve {
        Curve {
            gains: std::array::from_fn(|band| {
                self.gains[band] + (to.gains[band] - self.gains[band]) * position
            }),
            preamp: self.preamp + (to.preamp - self.preamp) * position,
        }
    }
}

fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

fn make_bank(curve: Curve, sample_rate: u32) -> [DirectForm1<f64>; EQ_BANDS] {
    let rate = f64::from(sample_rate);
    std::array::from_fn(|band| {
        DirectForm1::<f64>::new(band_coefficients(band, curve.gains[band], rate))
    })
}

pub struct EqProcessor {
    filters: Vec<[DirectForm1<f64>; EQ_BANDS]>,
    sample_rate: u32,
    enabled: bool,
    wet: f64,
    from: Curve,
    current: Curve,
    target: Curve,
    ramp_frame: usize,
    ramp_frames: usize,
    preamp_gain: f64,
    preamp_target: f64,
    smoothing: f64,
}

impl EqProcessor {
    pub fn new(sample_rate: u32, channels: usize, initial: EqParams) -> Self {
        let rate = sample_rate.max(1);
        let ch = channels.max(1);
        let curve = Curve::from_params(initial);
        let filters = (0..ch).map(|_| make_bank(curve, rate)).collect();
        let preamp_gain = db_to_gain(curve.preamp);
        Self {
            filters,
            sample_rate: rate,
            enabled: initial.enabled,
            wet: if initial.enabled { 1.0 } else { 0.0 },
            from: curve,
            current: curve,
            target: curve,
            ramp_frame: 0,
            ramp_frames: frames_for_ms(RAMP_MS, rate).max(1),
            preamp_gain,
            preamp_target: preamp_gain,
            smoothing: 1.0 - (-1.0 / frames_for_ms(SMOOTHING_MS, rate).max(1) as f64).exp(),
        }
    }

    pub fn set_params(&mut self, params: EqParams) {
        self.enabled = params.enabled;
        let target = Curve::from_params(params);
        if target != self.target {
            self.target = target;
            self.from = self.current;
            self.ramp_frame = 0;
        }
    }

    pub fn is_bypassed(&self) -> bool {
        !self.enabled && self.wet == 0.0
    }

    pub fn reset(&mut self) {
        for bank in &mut self.filters {
            for filter in bank {
                filter.reset_state();
            }
        }
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32], channels: usize) {
        if channels == 0 || samples.is_empty() {
            return;
        }
        if !self.enabled && self.wet == 0.0 {
            if self.current != self.target {
                self.apply(self.target);
                self.preamp_gain = self.preamp_target;
            }
            return;
        }
        if self.filters.len() < channels {
            let extra = channels - self.filters.len();
            self.filters
                .extend((0..extra).map(|_| make_bank(self.current, self.sample_rate)));
        }

        for frame in samples.chunks_exact_mut(channels) {
            self.advance_frame();
            if self.wet == 0.0 {
                for sample in frame.iter_mut() {
                    if !sample.is_finite() {
                        *sample = 0.0;
                    }
                }
                continue;
            }
            let wet = self.wet;
            let preamp = self.preamp_gain;
            for (sample, bank) in frame.iter_mut().zip(self.filters.iter_mut()) {
                let dry = if sample.is_finite() {
                    f64::from(*sample)
                } else {
                    0.0
                };
                let mut out = dry * preamp;
                for filter in bank.iter_mut() {
                    out = Biquad::run(filter, out);
                }
                *sample = (dry + (out - dry) * wet) as f32;
            }
        }
    }

    fn apply(&mut self, curve: Curve) {
        let rate = f64::from(self.sample_rate);
        for band in 0..EQ_BANDS {
            if curve.gains[band] == self.current.gains[band] {
                continue;
            }
            let coeffs = band_coefficients(band, curve.gains[band], rate);
            for bank in &mut self.filters {
                bank[band].update_coefficients(coeffs);
            }
        }
        self.current = curve;
        self.preamp_target = db_to_gain(curve.preamp);
    }

    fn advance_frame(&mut self) {
        let wet_target = if self.enabled { 1.0 } else { 0.0 };
        self.wet += (wet_target - self.wet) * self.smoothing;
        if !self.enabled && self.wet < BYPASS_BELOW {
            if self.wet > 0.0 {
                self.reset();
            }
            self.wet = 0.0;
        }

        if self.current != self.target {
            self.ramp_frame += 1;
            if self.wet == 0.0 || self.ramp_frame >= self.ramp_frames {
                self.apply(self.target);
            } else if self.ramp_frame.is_multiple_of(RAMP_STEP_FRAMES) {
                let pos = self.ramp_frame as f64 / self.ramp_frames as f64;
                self.apply(self.from.toward(self.target, pos));
            }
        }

        if self.wet == 0.0 {
            self.preamp_gain = self.preamp_target;
        } else {
            self.preamp_gain += (self.preamp_target - self.preamp_gain) * self.smoothing;
        }
    }
}
