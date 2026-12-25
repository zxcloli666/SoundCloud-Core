use std::future::Future;
use std::pin::Pin;

use bytes::Bytes;
use sc_api::{ApiError, Call};
use sc_audio_fp::CaptureAccumulator;
use tokio::time::{Instant, interval};

use crate::handle::Recognize;
use crate::model::RecognizePhase;
use crate::ports::{CaptureSource, CaptureStream};
use crate::wire::{RecognizeRequest, RecognizeResponse, RecognizeResponseStatus};

const MAX_ATTEMPTS: u8 = 3;
const MIN_FINAL_AUDIO_MS: u32 = 800;

type ProbeFuture = Pin<Box<dyn Future<Output = (u8, Result<RecognizeResponse, ApiError>)> + Send>>;

pub(crate) async fn run_session(
    recognize: Recognize,
    generation: u64,
    source: CaptureSource,
    mut stream: Box<dyn CaptureStream>,
) {
    let timing = recognize.0.timing;
    let mut acc = CaptureAccumulator::with_max_seconds(timing.max_duration_ms.div_ceil(1_000));
    let started = Instant::now();
    let mut last_level = Instant::now()
        .checked_sub(timing.level_interval)
        .unwrap_or_else(Instant::now);
    let mut ticker = interval(timing.elapsed_tick);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut next_attempt: u8 = 1;
    let mut next_probe_ms = timing.probe_at_ms[0];
    let mut in_flight: Option<ProbeFuture> = None;
    let mut stream_closed = false;

    loop {
        if !recognize.is_current(generation) {
            return;
        }

        if in_flight.is_none() && next_attempt <= MAX_ATTEMPTS && acc.elapsed_ms() >= next_probe_ms
        {
            in_flight = Some(start_probe(&recognize, generation, next_attempt, &acc));
        }

        tokio::select! {
            chunk = stream.next(), if !stream_closed => {
                match chunk {
                    Some(pcm) => {
                        let frame = acc.push_f32(&pcm.samples, pcm.sample_rate, pcm.channels);
                        if recognize.0.level.listening() && last_level.elapsed() >= timing.level_interval {
                            recognize.0.level.publish(Bytes::copy_from_slice(&frame.to_le_bytes()));
                            last_level = Instant::now();
                        }
                    }
                    None => {
                        stream_closed = true;
                        if in_flight.is_none() {
                            if acc.elapsed_ms() >= MIN_FINAL_AUDIO_MS && next_attempt <= MAX_ATTEMPTS {
                                in_flight = Some(start_probe(&recognize, generation, next_attempt, &acc));
                            } else {
                                finish_on_empty_or_no_match(&recognize, generation, acc.elapsed_ms());
                                return;
                            }
                        }
                    }
                }
            }
            outcome = poll_probe(&mut in_flight), if in_flight.is_some() => {
                in_flight = None;
                let (attempt, result) = outcome;
                if handle_probe_outcome(
                    &recognize,
                    generation,
                    source,
                    attempt,
                    result,
                    acc.elapsed_ms(),
                    &mut next_attempt,
                    &mut next_probe_ms,
                ) {
                    return;
                }
                if stream_closed {
                    recognize.finish_no_match(generation);
                    return;
                }
            }
            _ = ticker.tick() => {
                let wall_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let shown_ms = acc.elapsed_ms().max(wall_ms).min(timing.max_duration_ms);
                recognize.0.state.update(|s| {
                    if matches!(s.phase, RecognizePhase::Listening | RecognizePhase::Matching) {
                        s.elapsed_ms = shown_ms;
                    }
                });

                if wall_ms >= timing.max_duration_ms {
                    if let Some(pending) = in_flight.take() {
                        let (attempt, result) = pending.await;
                        let _ = handle_probe_outcome(
                            &recognize,
                            generation,
                            source,
                            attempt,
                            result,
                            acc.elapsed_ms(),
                            &mut next_attempt,
                            &mut next_probe_ms,
                        );
                        if recognize.is_current(generation) {
                            recognize.finish_no_match(generation);
                        }
                    } else if acc.elapsed_ms() >= MIN_FINAL_AUDIO_MS && next_attempt == 1 {
                        let (attempt, result) =
                            start_probe(&recognize, generation, next_attempt, &acc).await;
                        let done = handle_probe_outcome(
                            &recognize,
                            generation,
                            source,
                            attempt,
                            result,
                            acc.elapsed_ms(),
                            &mut next_attempt,
                            &mut next_probe_ms,
                        );
                        if !done && recognize.is_current(generation) {
                            recognize.finish_no_match(generation);
                        }
                    } else {
                        finish_on_empty_or_no_match(&recognize, generation, acc.elapsed_ms());
                    }
                    return;
                }
            }
        }
    }
}

fn start_probe(
    recognize: &Recognize,
    generation: u64,
    attempt: u8,
    acc: &CaptureAccumulator,
) -> ProbeFuture {
    if recognize.is_current(generation) {
        recognize.0.state.update(|s| {
            s.phase = RecognizePhase::Matching;
            s.attempt = attempt;
            s.elapsed_ms = acc.elapsed_ms().max(s.elapsed_ms);
        });
    }

    let probe = acc.build_probe();
    let req = RecognizeRequest {
        attempt,
        duration_ms: probe.duration_ms,
        locale: recognize.locale(),
        shazam_uri: probe.shazam_uri,
        local_fp: probe.local_fp,
    };
    let api = recognize.0.api.clone();
    let timeout = recognize.0.timing.request_timeout;

    Box::pin(async move {
        let call = Call::post("/recognize")
            .json(&req)
            .timeout(timeout)
            .silent(&[401, 429]);
        let res = api.call::<RecognizeResponse>(call).await;
        (attempt, res)
    })
}

async fn poll_probe(slot: &mut Option<ProbeFuture>) -> (u8, Result<RecognizeResponse, ApiError>) {
    match slot.as_mut() {
        Some(fut) => fut.await,
        None => std::future::pending().await,
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_probe_outcome(
    recognize: &Recognize,
    generation: u64,
    source: CaptureSource,
    attempt: u8,
    outcome: Result<RecognizeResponse, ApiError>,
    audio_ms: u32,
    next_attempt: &mut u8,
    next_probe_ms: &mut u32,
) -> bool {
    if !recognize.is_current(generation) {
        return true;
    }

    match outcome {
        Ok(resp) => match resp.status {
            RecognizeResponseStatus::Matched => match resp.matched.and_then(|m| m.into_match()) {
                Some(matched) => {
                    recognize.finish_matched(generation, source, matched);
                    true
                }
                None => {
                    recognize.finish_no_match(generation);
                    true
                }
            },
            RecognizeResponseStatus::Retry => advance_or_finish(
                recognize,
                generation,
                attempt,
                resp.retry_after_ms,
                audio_ms,
                next_attempt,
                next_probe_ms,
            ),
            RecognizeResponseStatus::NoMatch => {
                if resp.retry_after_ms.is_some() && attempt < MAX_ATTEMPTS {
                    advance_or_finish(
                        recognize,
                        generation,
                        attempt,
                        resp.retry_after_ms,
                        audio_ms,
                        next_attempt,
                        next_probe_ms,
                    )
                } else {
                    recognize.finish_no_match(generation);
                    true
                }
            }
        },
        Err(err) => {
            if err.rate_limited() {
                recognize.finish_error(generation, "rate_limited", "recognize.rate_limited");
                return true;
            }
            if err.status() == Some(401) {
                recognize.finish_error(generation, "unauthorized", "recognize.unauthorized");
                return true;
            }
            if attempt >= MAX_ATTEMPTS {
                recognize.finish_error(generation, "network_error", "recognize.network_error");
                return true;
            }
            advance_or_finish(
                recognize,
                generation,
                attempt,
                None,
                audio_ms,
                next_attempt,
                next_probe_ms,
            )
        }
    }
}

fn advance_or_finish(
    recognize: &Recognize,
    generation: u64,
    attempt: u8,
    retry_after_ms: Option<u32>,
    audio_ms: u32,
    next_attempt: &mut u8,
    next_probe_ms: &mut u32,
) -> bool {
    if attempt >= MAX_ATTEMPTS {
        recognize.finish_no_match(generation);
        return true;
    }
    let next = attempt + 1;
    *next_attempt = next;
    let timing = recognize.0.timing;
    let scheduled_ms = timing.probe_at_ms[(next - 1) as usize];
    let latest_probe_ms = timing.max_duration_ms.saturating_sub(1_500).max(audio_ms);
    let desired = match retry_after_ms {
        Some(delta) => audio_ms.saturating_add(delta.clamp(250, 3_500)),
        None => scheduled_ms.max(audio_ms.saturating_add(500)),
    };
    *next_probe_ms = desired.min(latest_probe_ms);
    recognize.0.state.update(|s| {
        s.phase = RecognizePhase::Listening;
    });
    false
}

fn finish_on_empty_or_no_match(recognize: &Recognize, generation: u64, audio_ms: u32) {
    if audio_ms < MIN_FINAL_AUDIO_MS {
        recognize.finish_error(generation, "no_audio", "recognize.no_audio");
    } else {
        recognize.finish_no_match(generation);
    }
}
