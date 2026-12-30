use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sc_api::Call;
use sc_audio::{MONO_16K_RATE, decode_mono_16k_head};
use sc_audio_fp::CaptureAccumulator;

use crate::handle::Recognize;
use crate::model::RecognizePhase;
use crate::ports::CaptureSource;
use crate::wire::{RecognizeRequest, RecognizeResponse, RecognizeResponseStatus};

const MAX_FILE_DECODE_SECS: usize = 45;
const MIN_FILE_AUDIO_MS: u32 = 800;

pub(crate) async fn run_file_session(
    recognize: Recognize,
    generation: u64,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
) {
    let max_samples = MAX_FILE_DECODE_SECS * MONO_16K_RATE as usize;
    let cancel_decode = cancel.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        decode_mono_16k_head(&path, max_samples, Some(&cancel_decode))
    })
    .await;

    if !recognize.is_current(generation) || cancel.load(Ordering::Relaxed) {
        return;
    }

    let samples = match decoded {
        Ok(Ok(samples)) => samples,
        Ok(Err(error)) => {
            tracing::warn!(%error, "[Recognize] audio file decode failed");
            recognize.finish_error(generation, "file_decode_failed", "recognize.failed");
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "[Recognize] audio file decode task failed");
            recognize.finish_error(generation, "file_decode_failed", "recognize.failed");
            return;
        }
    };

    let total_ms = ((samples.len() as u64) * 1_000 / u64::from(MONO_16K_RATE)) as u32;
    if total_ms < MIN_FILE_AUDIO_MS {
        recognize.finish_error(generation, "no_audio", "recognize.no_audio");
        return;
    }

    let timing = recognize.0.timing;
    let window_secs = timing.max_duration_ms.div_ceil(1_000).max(1);
    let window_samples = (window_secs as usize) * MONO_16K_RATE as usize;
    let windows = file_windows(samples.len(), window_samples);
    let window_count = windows.len();
    let mut had_ok = false;

    for (idx, (start, end)) in windows.into_iter().enumerate() {
        if !recognize.is_current(generation) {
            return;
        }
        let attempt = (idx + 1) as u8;
        let slice = &samples[start..end];
        let mut acc = CaptureAccumulator::with_max_seconds(window_secs);
        acc.push_f32(slice, MONO_16K_RATE, 1);
        let elapsed_ms = acc.elapsed_ms();

        recognize.0.state.update(|s| {
            s.phase = RecognizePhase::Matching;
            s.attempt = attempt;
            s.elapsed_ms = elapsed_ms;
        });

        let probe = acc.build_probe();
        let req = RecognizeRequest {
            attempt,
            duration_ms: probe.duration_ms,
            locale: recognize.locale(),
            shazam_uri: probe.shazam_uri,
            local_fp: probe.local_fp,
        };
        let call = Call::post("/recognize")
            .json(&req)
            .timeout(timing.request_timeout)
            .silent(&[401, 429]);
        let outcome = recognize.0.api.call::<RecognizeResponse>(call).await;

        if !recognize.is_current(generation) {
            return;
        }

        match outcome {
            Ok(resp) => {
                had_ok = true;
                match resp.status {
                    RecognizeResponseStatus::Matched => {
                        match resp.matched.and_then(|m| m.into_match()) {
                            Some(matched) => {
                                recognize.finish_matched(generation, CaptureSource::File, matched)
                            }
                            None => recognize.finish_no_match(generation),
                        }
                        return;
                    }
                    RecognizeResponseStatus::Retry | RecognizeResponseStatus::NoMatch => {}
                }
            }
            Err(err) => {
                if err.rate_limited() {
                    recognize.finish_error(generation, "rate_limited", "recognize.rate_limited");
                    return;
                }
                if err.status() == Some(401) {
                    recognize.finish_error(generation, "unauthorized", "recognize.unauthorized");
                    return;
                }
                if idx + 1 >= window_count && !had_ok {
                    recognize.finish_error(generation, "network_error", "recognize.network_error");
                    return;
                }
            }
        }
    }

    if recognize.is_current(generation) {
        recognize.finish_no_match(generation);
    }
}

fn file_windows(total_samples: usize, window_samples: usize) -> Vec<(usize, usize)> {
    if total_samples <= window_samples {
        return vec![(0, total_samples)];
    }
    let mut windows = vec![(0, window_samples)];
    let mid = (total_samples / 3).min(total_samples - window_samples);
    if mid > window_samples / 2 {
        windows.push((mid, mid + window_samples));
    }
    let tail = total_samples - window_samples;
    if tail > windows.last().map_or(0, |&(s, _)| s) + window_samples / 3 {
        windows.push((tail, total_samples));
    }
    windows
}
