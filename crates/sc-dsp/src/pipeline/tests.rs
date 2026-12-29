use super::*;
#[cfg(feature = "eq")]
use crate::eq::EqProcessor;
#[cfg(feature = "fx")]
use crate::fx::{EffectsChain, EffectsParams};
#[cfg(feature = "limiter")]
use crate::limiter::LookaheadLimiter;
#[cfg(feature = "fx")]
use crate::types::FxSettings;
#[cfg(feature = "eq")]
use crate::types::{EQ_BANDS, EqParams};

fn sine(rate: u32, channels: usize, freq: f32, frames: usize, amp: f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let s = (std::f32::consts::TAU * freq * (i as f32 / rate as f32)).sin() * amp;
            std::iter::repeat_n(s, channels)
        })
        .collect()
}

#[test]
fn bypass_leaves_samples_bit_exact_and_reports_bypassed() {
    let control = DspControl::new();
    let mut pipe = DspPipeline::new(48_000, 2, control.clone());
    assert!(pipe.is_bypassed() && control.is_bypassed() && control.is_effectively_bypassed());

    let original = vec![0.125f32, -0.25, 0.5, -0.75, 0.1, -0.1];
    let mut buf = original.clone();
    pipe.process_interleaved(&mut buf);
    assert_eq!(buf, original);
    #[cfg(feature = "diag")]
    assert!(control.stats().snapshot().bypassed);
}

#[cfg(all(feature = "eq", feature = "limiter"))]
#[test]
fn eq_boost_and_limiter_keep_peaks_under_ceiling() {
    let control = DspControl::new();
    control.set_eq(EqParams {
        enabled: true,
        gains: [12.0; EQ_BANDS],
        preamp: 0.0,
    });
    assert!(!control.is_effectively_bypassed());
    let mut pipe = DspPipeline::new(48_000, 2, control.clone());
    assert!(!pipe.is_bypassed());

    let mut buf = sine(48_000, 2, 440.0, 4800, 0.5);
    pipe.process_interleaved(&mut buf);
    let peak = buf[2000..].iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!(peak <= 1.02, "peak={peak}");
    #[cfg(feature = "diag")]
    {
        let snap = control.stats().snapshot();
        assert!(!snap.bypassed && snap.active_stages.contains(&"eq".to_owned()));
    }
}

#[cfg(all(feature = "eq", feature = "fx", feature = "limiter"))]
#[test]
fn nan_and_inf_never_poison_eq_fx_or_limiter() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
    let clean = sine(48_000, 2, 440.0, 512, 0.4);
    let with_bad = || [bad.as_slice(), clean.as_slice()].concat();

    let eq_params = EqParams {
        enabled: true,
        gains: [6.0; EQ_BANDS],
        preamp: 0.0,
    };
    let mut eq = EqProcessor::new(48_000, 2, eq_params);
    let mut eq_buf = with_bad();
    eq.process_interleaved(&mut eq_buf, 2);
    assert!(eq_buf.iter().all(|s| s.is_finite()) && eq_buf[256..].iter().any(|s| s.abs() > 0.1));

    let fx_settings = FxSettings {
        reverb: 0.4,
        bass_db: 6.0,
        ..FxSettings::default()
    };
    let fx_params = std::sync::Arc::new(EffectsParams::new());
    fx_params.set_premium(true);
    fx_params.set(fx_settings);
    let mut fx = EffectsChain::new(fx_params, 48_000);
    let mut fx_buf = with_bad();
    fx.process_interleaved(&mut fx_buf, 2);
    assert!(fx_buf.iter().all(|s| s.is_finite()) && fx_buf[256..].iter().any(|s| s.abs() > 0.1));

    let mut limiter = LookaheadLimiter::new(2, 48_000);
    let mut lim_buf = with_bad();
    limiter.process_interleaved(&mut lim_buf);
    assert!(lim_buf.iter().all(|s| s.is_finite()) && lim_buf[256..].iter().any(|s| s.abs() > 0.1));

    let control = DspControl::new();
    control.set_eq(eq_params);
    control.set_premium(true);
    control.set_fx(fx_settings);
    let mut pipe = DspPipeline::new(48_000, 2, control);
    let mut pipe_buf = with_bad();
    pipe.process_interleaved(&mut pipe_buf);
    assert!(
        pipe_buf.iter().all(|s| s.is_finite()) && pipe_buf[256..].iter().any(|s| s.abs() > 0.1)
    );
}

#[cfg(feature = "eq")]
#[test]
fn eq_processes_mono_and_four_channels() {
    let params = EqParams {
        enabled: true,
        gains: [0.0; EQ_BANDS],
        preamp: -12.0,
    };

    let mut mono = EqProcessor::new(48_000, 1, params);
    let mut mono_buf = sine(48_000, 1, 1000.0, 512, 0.5);
    mono.process_interleaved(&mut mono_buf, 1);
    let mono_peak = mono_buf[256..].iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!((mono_peak - 0.1255).abs() < 0.01, "mono_peak={mono_peak}");

    let mut quad = EqProcessor::new(48_000, 4, params);
    let mut quad_buf = sine(48_000, 4, 1000.0, 512, 0.5);
    quad.process_interleaved(&mut quad_buf, 4);
    for ch in 0..4 {
        let peak = quad_buf[256 * 4..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|f| f[ch].abs())
            .fold(0.0f32, f32::max);
        assert!((peak - 0.1255).abs() < 0.01, "ch={ch} peak={peak}");
    }
}

#[cfg(feature = "fx")]
#[test]
fn mono_fx_processes_single_channel() {
    let control = DspControl::new();
    control.set_premium(true);
    control.set_fx(FxSettings {
        reverb: 0.5,
        bass_db: 6.0,
        ..FxSettings::default()
    });
    let mut pipe = DspPipeline::new(48_000, 1, control);
    let dry = sine(48_000, 1, 80.0, 4096, 0.4);
    let mut wet = dry.clone();
    pipe.process_interleaved(&mut wet);
    assert!(wet.iter().all(|s| s.is_finite()));
    let diff = dry
        .iter()
        .zip(&wet)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(diff > 0.05, "diff={diff}");
}

#[cfg(all(feature = "eq", feature = "fx", feature = "limiter"))]
#[test]
fn effective_bypassed_waits_for_tails_and_resets_limiter() {
    let control = DspControl::new();
    control.set_eq(EqParams {
        enabled: true,
        gains: [12.0; EQ_BANDS],
        preamp: 0.0,
    });
    control.set_premium(true);
    control.set_fx(FxSettings {
        bass_db: 8.0,
        ..FxSettings::default()
    });
    let mut pipe = DspPipeline::new(48_000, 2, control.clone());
    assert!(!control.is_effectively_bypassed());

    pipe.process_interleaved(&mut sine(48_000, 2, 120.0, 2048, 0.9));
    assert!(pipe.limiter.gain_reduction_db() < -1.0);

    control.set_eq(EqParams::default());
    control.set_fx(FxSettings::default());
    assert!(control.is_bypassed() && !control.is_effectively_bypassed());

    pipe.process_interleaved(&mut sine(48_000, 2, 120.0, 64, 0.2));
    assert!(!control.is_effectively_bypassed());

    pipe.process_interleaved(&mut sine(48_000, 2, 120.0, 48_000, 0.2));
    assert!(control.is_effectively_bypassed());
    assert_eq!(pipe.limiter.gain_reduction_db(), 0.0);
}

#[cfg(feature = "pitch")]
#[test]
fn pitch_handles_unaligned_buffers_and_fades_back_to_bypass() {
    let control = DspControl::new();
    control.set_pitch_ratio(1.25);
    let mut pipe = DspPipeline::new(48_000, 2, control.clone());
    let mut unaligned = sine(48_000, 2, 440.0, 256, 0.4);
    unaligned.push(0.42);
    pipe.process_interleaved(&mut unaligned);
    assert_eq!(*unaligned.last().unwrap(), 0.42);
    assert!(unaligned.iter().all(|s| s.is_finite()));

    control.set_pitch_ratio(1.0);
    pipe.process_interleaved(&mut sine(48_000, 2, 440.0, 64, 0.4));
    assert!(!control.is_effectively_bypassed());

    pipe.process_interleaved(&mut sine(48_000, 2, 440.0, 4096, 0.4));
    assert!(control.is_effectively_bypassed());
}

#[cfg(feature = "analyser")]
#[test]
fn lock_free_spectrum_bins_publishes_and_clears() {
    let control = DspControl::new();
    control.set_analyser_enabled(true);
    let mut pipe = DspPipeline::new(48_000, 2, control.clone());
    pipe.process_interleaved(&mut sine(48_000, 2, 1000.0, 1024, 0.8));
    assert!(control.spectrum_bins().iter().any(|&v| v > 0.05));

    control.set_analyser_enabled(false);
    assert!(control.spectrum_bins().iter().all(|&v| v == 0.0));
}
