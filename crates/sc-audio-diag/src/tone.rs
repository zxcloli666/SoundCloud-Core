use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToneKind {
    Sine {
        hz: f32,
        amplitude: f32,
    },
    Impulse {
        amplitude: f32,
    },
    Sweep {
        start_hz: f32,
        end_hz: f32,
        amplitude: f32,
    },
}

pub fn generate_stereo_tone(kind: ToneKind, sample_rate: u32, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    let sr = sample_rate.max(1) as f32;
    match kind {
        ToneKind::Sine { hz, amplitude } => {
            for i in 0..frames {
                let sample = (TAU * hz * (i as f32 / sr)).sin() * amplitude;
                out.push(sample);
                out.push(sample);
            }
        }
        ToneKind::Impulse { amplitude } => {
            for i in 0..frames {
                let sample = if i == 0 { amplitude } else { 0.0 };
                out.push(sample);
                out.push(sample);
            }
        }
        ToneKind::Sweep {
            start_hz,
            end_hz,
            amplitude,
        } => {
            let duration = (frames.max(1) as f32) / sr;
            let f0 = start_hz.max(1.0);
            let f1 = end_hz.max(f0 + 1.0);
            let k = (f1 / f0).ln() / duration;
            for i in 0..frames {
                let t = i as f32 / sr;
                let phase = TAU * f0 * ((k * t).exp() - 1.0) / k;
                let sample = phase.sin() * amplitude;
                out.push(sample);
                out.push(sample);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_expected_frame_counts() {
        let sine = generate_stereo_tone(
            ToneKind::Sine {
                hz: 1000.0,
                amplitude: 0.5,
            },
            48_000,
            480,
        );
        assert_eq!(sine.len(), 960);
        let impulse = generate_stereo_tone(ToneKind::Impulse { amplitude: 0.8 }, 48_000, 64);
        assert_eq!(impulse[0], 0.8);
        assert_eq!(impulse[1], 0.8);
        assert_eq!(impulse[2], 0.0);
        let sweep = generate_stereo_tone(
            ToneKind::Sweep {
                start_hz: 20.0,
                end_hz: 20_000.0,
                amplitude: 0.25,
            },
            48_000,
            480,
        );
        assert_eq!(sweep.len(), 960);
    }
}
